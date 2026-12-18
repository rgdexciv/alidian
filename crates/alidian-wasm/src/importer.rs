//! Reads a dropped file and indexes it. Runs in a worker with its own copy
//! of the engine, so a huge or damaged file cannot stall or take down the
//! view.
//!
//! Files up to a size the owner sets are indexed in memory. Larger ones are
//! indexed in parts kept in this site's private storage; the result is kept
//! there too, so the same file opens at once the next time.

use crate::jsfile::JsFile;
use crate::opfs::OpfsFile;
use alidian_core::cloud::Points;
use alidian_core::export::{self, Job};
use alidian_core::io::{self, OpenOpts, PointSource, TextLayout, Vlr, XyzColumns};
use alidian_core::octree::{self, build_out_of_core, node_key, BuildOpts, Built, ChunkStore, LogStore, Octree, BUCKET_LIMIT};
use alidian_core::scene;
use std::io::{Read, Seek, SeekFrom};
use wasm_bindgen::prelude::*;
use web_sys::FileSystemSyncAccessHandle;

/// Largest cloud the in-memory indexer takes on. Beyond this the worker
/// would run out of memory before finishing.
const MAX_POINTS: u64 = 30_000_000;
/// Most points written to one exported file; the file is made in memory.
const MAX_EXPORT: u64 = 30_000_000;
/// Bytes a point takes at least in the smallest text files, for guessing how
/// many points a file without a count holds.
const TEXT_BYTES_PER_POINT: f64 = 24.0;

enum Index {
    Nothing,
    Memory(Built),
    Large { store: LogStore<OpfsFile>, tree: Octree, warnings: Vec<String> },
}

#[wasm_bindgen]
pub struct Importer {
    file: web_sys::File,
    source: Option<Box<dyn PointSource>>,
    large_above: u64,
    index: Index,
    /// The output store of a large file, made fresh and waiting to be filled.
    cache: Option<LogStore<OpfsFile>>,
    format: &'static str,
    note: String,
    /// The source's coordinate-system records, written back into LAS exports.
    crs: Vec<Vlr>,
    /// How a text file's columns were read, and the roles asked for, if any.
    layout: Option<TextLayout>,
    roles: Option<Vec<String>>,
    /// Point changes kept for undoing: their number, and each changed point's
    /// part, place and what it had before.
    undo: Vec<(u32, Kept)>,
    next_undo: u32,
    /// The index built again by the last move, for the page to take once.
    moved: Option<Vec<u8>>,
    /// Moves made of a large cloud: each one's index has its own storage file.
    moves: u32,
}

/// Changes kept for undoing, at most.
const KEPT_CHANGES: usize = 4;
/// Points a colouring keeps the old colours of, at most (about 100 MB).
const MOST_KEPT_COLOURS: usize = 8_000_000;
/// Points a class change keeps the old classes of, at most (about 40 MB).
const MOST_KEPT_CLASSES: usize = 8_000_000;

/// A change kept for undoing: each changed point's part, place and what it had.
enum Kept {
    Classes(alidian_core::analysis::ClassChanges),
    Colours(Vec<(u32, u32, [u8; 3])>),
}

/// What colouring the parts of a cloud did, part by part.
#[derive(Default)]
struct Tally {
    coloured: usize,
    outside: usize,
    changed_points: usize,
    changed: Vec<u32>,
    kept: Vec<(u32, u32, [u8; 3])>,
    keep: bool,
}

impl Tally {
    fn add(&mut self, node: u32, done: alidian_core::analysis::colour::Coloured) {
        self.coloured += done.coloured;
        self.outside += done.outside;
        if done.before.is_empty() {
            return;
        }
        self.changed.push(node);
        self.changed_points += done.before.len();
        if self.keep {
            if self.kept.len() + done.before.len() > MOST_KEPT_COLOURS {
                self.keep = false;
                self.kept = Vec::new();
            } else {
                self.kept.extend(done.before.into_iter().map(|(at, c)| (node, at, c)));
            }
        }
    }
}

/// An image's width and height from its first bytes, refused when it is not
/// PNG or JPEG or holds more than 64 megapixels.
#[wasm_bindgen]
pub fn image_size(head: &[u8]) -> Result<Vec<u32>, JsValue> {
    alidian_core::analysis::colour::image_size(head).map(|(w, h)| vec![w, h]).map_err(fail)
}

/// Every point of a large cloud, read from its store a part at a time.
struct StoreCloud<'a> {
    store: &'a LogStore<OpfsFile>,
    tree: &'a Octree,
}

impl alidian_core::analysis::Cloud for StoreCloud<'_> {
    fn count(&self) -> u64 {
        self.tree.total
    }

    fn each_in(&self, lo: [f64; 3], hi: [f64; 3], each: &mut dyn FnMut(&alidian_core::analysis::Chunk) -> bool) {
        for (node, part) in self.tree.nodes.iter().enumerate() {
            if part.count == 0 || !alidian_core::analysis::part_meets(self.tree.origin, part, lo, hi) {
                continue;
            }
            let Ok(points) = self.store.get(&node_key(node as u32)).map_err(|e| e.to_string()).and_then(|b| scene::decode_node(&b).map_err(|e| e.to_string())) else {
                continue;
            };
            if !each(&alidian_core::analysis::chunk_of(self.tree.origin, node as u32, &points)) {
                return;
            }
        }
    }

    fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let t = self.tree;
        (t.total > 0).then(|| ([0, 1, 2].map(|k| t.origin[k] + f64::from(t.min[k])), [0, 1, 2].map(|k| t.origin[k] + f64::from(t.max[k]))))
    }

    fn each(&self, each: &mut dyn FnMut(&alidian_core::analysis::Chunk) -> bool) {
        for node in 0..self.tree.nodes.len() as u32 {
            let Ok(points) = self.store.get(&node_key(node)).map_err(|e| e.to_string()).and_then(|b| scene::decode_node(&b).map_err(|e| e.to_string())) else {
                continue;
            };
            if !each(&alidian_core::analysis::chunk_of(self.tree.origin, node, &points)) {
                return;
            }
        }
    }
}

/// What a move or a conversion of a cloud's index says when it is done.
fn moved_outcome(job: &alidian_core::analysis::Job, points: u64) -> alidian_core::analysis::Outcome {
    use alidian_core::analysis::{Job, Outcome};
    match job {
        Job::Move { transform } => Outcome { message: format!("Moved {points} points; the cloud's index was built again."), transform: Some(*transform), ..Outcome::default() },
        Job::Convert { to, .. } => Outcome { message: format!("Converted {points} points to {}; the cloud's index was built again.", to.name()), ..Outcome::default() },
        _ => Outcome::default(),
    }
}

fn fail(message: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&message.to_string()).into()
}

/// What a finished large index keeps beside its tree.
fn info_json(format: &str, points: u64, warnings: &[String], crs: &[Vlr]) -> String {
    serde_json::json!({ "format": format, "points": points, "warnings": warnings, "crs": crs }).to_string()
}

#[wasm_bindgen]
impl Importer {
    #[wasm_bindgen(constructor)]
    pub fn new(file: web_sys::File) -> Importer {
        Importer { file, source: None, large_above: u64::MAX, index: Index::Nothing, cache: None, format: "", note: String::new(), crs: Vec::new(), layout: None, roles: None, undo: Vec::new(), next_undo: 0, moved: None, moves: 0 }
    }

    /// Open the file and decide how to index it: `true` when it has more
    /// points than `large_above` (or than fit in memory) and must be indexed
    /// in parts.
    pub fn prepare(&mut self, large_above: f64, columns: Option<Vec<String>>) -> Result<bool, JsValue> {
        let name = self.file.name();
        let mut file = JsFile::new(self.file.clone()).map_err(|e| fail(format!("The file could not be read: {e}.")))?;
        let mut head = [0u8; 512];
        let got = file.read(&mut head).map_err(|e| fail(format!("The file could not be read: {e}.")))?;
        file.seek(SeekFrom::Start(0)).map_err(fail)?;
        let format = io::sniff(&head[..got], &name).ok_or_else(|| {
            let image = [".png", ".jpg", ".jpeg", ".tif", ".tiff"].iter().any(|e| name.to_lowercase().ends_with(e));
            let hint = if image { " An image colours an open cloud when it is picked with its world file (.pgw or .jgw), in the Survey panel." } else { "" };
            fail(format!("This kind of file is not supported. Alidian opens LAS, LAZ, PLY, PCD, E57 and text point files (XYZ, TXT, CSV, PTS).{hint}"))
        })?;
        self.format = format.name();
        let xyz_columns = match &columns {
            Some(roles) => Some(XyzColumns::from_roles(roles).map_err(fail)?),
            None => None,
        };
        self.roles = columns;
        let source = io::open(Box::new(file), format, &OpenOpts { xyz_columns }).map_err(fail)?;
        self.layout = source.info().layout.clone();
        let count = source.info().count.unwrap_or((self.file.size().max(0.0) / TEXT_BYTES_PER_POINT) as u64);
        self.large_above = if large_above.is_finite() && large_above >= 1.0 { large_above as u64 } else { u64::MAX };
        self.source = Some(source);
        Ok(count > self.large_above.min(MAX_POINTS))
    }

    /// The name this file's index is kept under: its name, size and when it
    /// was last changed, so a changed file is indexed again.
    pub fn cache_name(&self) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        // Columns chosen by hand make a different index of the same file.
        let key = format!("{}|{}|{}|{}", self.file.name(), self.file.size(), self.file.last_modified(), self.roles.as_ref().map(|r| r.join(",")).unwrap_or_default());
        for byte in key.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        format!("scene-{hash:016x}")
    }

    /// Take the file where this file's index is kept. When it holds a
    /// finished index, that is opened and its tree returned, and nothing is
    /// read from the file at all. Otherwise it is emptied for `run_large`.
    pub fn open_cached(&mut self, handle: FileSystemSyncAccessHandle) -> Result<Option<js_sys::Uint8Array>, JsValue> {
        let (store, opened) = LogStore::open_or_create(OpfsFile::new(handle)).map_err(fail)?;
        if opened {
            let read = (|| -> Option<(Octree, Vec<u8>, serde_json::Value)> {
                let bytes = store.get("tree").ok()?;
                let tree = scene::tree_from_bytes(&bytes).ok()?;
                let info: serde_json::Value = serde_json::from_slice(&store.get("info").ok()?).ok()?;
                Some((tree, bytes, info))
            })();
            if let Some((tree, bytes, info)) = read {
                let warnings = info["warnings"].as_array().map(|w| w.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
                self.crs = serde_json::from_value(info["crs"].clone()).unwrap_or_default();
                self.index = Index::Large { store, tree, warnings };
                self.note = "opened at once: indexed on an earlier visit".into();
                return Ok(Some(js_sys::Uint8Array::from(&bytes[..])));
            }
            // Sealed but not an index this version can use: start again.
            self.cache = Some(LogStore::create(store.into_inner()).map_err(fail)?);
            return Ok(None);
        }
        self.cache = Some(store);
        Ok(None)
    }

    /// Index a large file in parts. `scratch` is a file for sorting the
    /// points, emptied and closed when done; the index goes to the file given
    /// to `open_cached`, sealed so the next visit opens it at once.
    pub fn run_large(&mut self, scratch: FileSystemSyncAccessHandle, on_progress: &js_sys::Function) -> Result<js_sys::Uint8Array, JsValue> {
        let mut out = self.cache.take().ok_or_else(|| fail("The index file was not opened first."))?;
        let mut source = self.source.take().ok_or_else(|| fail("The file was not opened first."))?;
        let mut work = LogStore::create(OpfsFile::new(scratch)).map_err(fail)?;
        let limit = (self.large_above / 10).clamp(1_000, BUCKET_LIMIT);
        let mut last = -1.0_f32;
        let mut report = |value: f32| {
            if value - last >= 0.005 || value >= 1.0 {
                last = value;
                let _ = on_progress.call1(&JsValue::NULL, &JsValue::from_f64(f64::from(value)));
            }
        };
        let built = build_out_of_core(&mut *source, &mut work, &mut out, &BuildOpts::default(), limit, &mut report).map_err(fail)?;
        drop(work);
        let tree = scene::tree_to_bytes(&built.tree);
        out.put("tree", &tree).map_err(fail)?;
        out.put("info", info_json(self.format, built.tree.total, &built.info.warnings, &built.info.crs).as_bytes()).map_err(fail)?;
        self.crs = built.info.crs.clone();
        out.seal().map_err(fail)?;
        self.index = Index::Large { store: out, tree: built.tree, warnings: built.info.warnings };
        self.note = "indexed in parts".into();
        Ok(js_sys::Uint8Array::from(&tree[..]))
    }

    /// Read and index the file in memory, calling `on_progress` with values
    /// from 0 to 1. Returns the tree as bytes for `Engine.scene_open`.
    pub fn run(&mut self, on_progress: &js_sys::Function) -> Result<js_sys::Uint8Array, JsValue> {
        if self.source.is_none() {
            self.prepare(f64::INFINITY, None)?;
        }
        let mut source = self.source.take().ok_or_else(|| fail("The file was not opened first."))?;
        if let Some(count) = source.info().count.filter(|n| *n > MAX_POINTS) {
            return Err(fail(format!("This file holds {count} points, more than fit in memory. Lower \"Index in parts above\" in Settings to index it in parts.")));
        }
        let mut last = -1.0_f32;
        let mut report = |value: f32| {
            if value - last >= 0.005 || value >= 1.0 {
                last = value;
                // A failing progress callback must not stop the import.
                let _ = on_progress.call1(&JsValue::NULL, &JsValue::from_f64(f64::from(value)));
            }
        };
        let built = octree::build(&mut *source, &BuildOpts::default(), &mut report).map_err(fail)?;
        let tree = scene::tree_to_bytes(&built.tree);
        self.crs = built.info.crs.clone();
        self.index = Index::Memory(built);
        Ok(js_sys::Uint8Array::from(&tree[..]))
    }

    /// The points of one node, as bytes for `Engine.node_load`.
    pub fn node(&self, id: u32) -> Result<js_sys::Uint8Array, JsValue> {
        match &self.index {
            Index::Memory(built) => {
                let chunk = built.chunks.get(id as usize).ok_or_else(|| fail(format!("There is no node {id}.")))?;
                Ok(js_sys::Uint8Array::from(&scene::encode_node(chunk)[..]))
            }
            Index::Large { store, .. } => Ok(js_sys::Uint8Array::from(&store.get(&node_key(id)).map_err(fail)?[..])),
            Index::Nothing => Err(fail("No file is open.")),
        }
    }

    /// Run an analysis (a `Job` as JSON) over every point of the cloud and
    /// write the point changes it makes into the cloud, keeping what they
    /// replace for undoing. The outcome comes back as JSON.
    /// For a job that builds a large cloud's index again (a move), the name
    /// of the storage files the page must hand to `analyse_large`, without
    /// their ending; none for every other job.
    pub fn files_for(&self, spec: &str) -> Option<String> {
        let job: alidian_core::analysis::Job = serde_json::from_str(spec).ok()?;
        (matches!(job, alidian_core::analysis::Job::Move { .. } | alidian_core::analysis::Job::Convert { .. }) && matches!(self.index, Index::Large { .. })).then(|| format!("{}-moved-{}", self.cache_name(), self.moves + 1))
    }

    /// The storage file of the large cloud's index before the last move, for
    /// the page to remove; none when that was the kept index of the file.
    pub fn moved_before(&self) -> Option<String> {
        (self.moves > 1).then(|| format!("{}-moved-{}", self.cache_name(), self.moves - 1))
    }

    /// Move or convert a large cloud: every point read part by part from its
    /// index, moved, and indexed again in parts into `out` (`scratch` for sorting).
    /// The file's kept index stays as it was, for the next visit.
    pub fn analyse_large(&mut self, spec: &str, scratch: FileSystemSyncAccessHandle, out: FileSystemSyncAccessHandle, on_progress: &js_sys::Function) -> Result<String, JsValue> {
        use alidian_core::analysis::{register, Job};
        let job: Job = serde_json::from_str(spec).map_err(|e| fail(format!("That analysis could not be read: {e}")))?;
        let motion = register::Motion::of(&job).ok_or_else(|| fail("Only a move or a conversion is run in storage files."))?.map_err(fail)?;
        let Index::Large { store, tree, warnings } = &self.index else {
            return Err(fail("This cloud is held in memory: it is moved there."));
        };
        let mut work = LogStore::create(OpfsFile::new(scratch)).map_err(fail)?;
        let mut target = LogStore::create(OpfsFile::new(out)).map_err(fail)?;
        let limit = (self.large_above / 10).clamp(1_000, BUCKET_LIMIT);
        let mut report = |value: f32| {
            let _ = on_progress.call1(&JsValue::NULL, &JsValue::from_f64(f64::from(value)));
        };
        let mut source = register::MovedSource::new(tree, motion, |k| scene::decode_node(&store.get(&node_key(k as u32))?));
        let built = build_out_of_core(&mut source, &mut work, &mut target, &BuildOpts::default(), limit, &mut report).map_err(fail)?;
        drop(source);
        drop(work);
        let bytes = scene::tree_to_bytes(&built.tree);
        // Not sealed: this index is for this visit only.
        target.put("tree", &bytes).map_err(fail)?;
        let warnings = warnings.clone();
        let points = built.tree.total;
        self.index = Index::Large { store: target, tree: built.tree, warnings };
        self.moves += 1;
        self.undo.clear();
        self.moved = Some(bytes);
        serde_json::to_string(&moved_outcome(&job, points)).map_err(fail)
    }

    /// The index the last move built, once.
    pub fn take_moved(&mut self) -> Option<js_sys::Uint8Array> {
        self.moved.take().map(|b| js_sys::Uint8Array::from(&b[..]))
    }

    pub fn analyse(&mut self, spec: &str, on_progress: &js_sys::Function) -> Result<String, JsValue> {
        use alidian_core::analysis::{self as analysis, register, Job, MemoryCloud, Outcome};
        let job: Job = serde_json::from_str(spec).map_err(|e| fail(format!("That analysis could not be read: {e}")))?;
        // The page hears of progress in steps of half a percent, not every part.
        let mut last = -1.0_f32;
        let mut progress = |value: f32| {
            if value - last >= 0.005 || value >= 1.0 {
                last = value;
                let _ = on_progress.call1(&JsValue::NULL, &JsValue::from_f64(f64::from(value)));
            }
        };
        if let Some(motion) = register::Motion::of(&job) {
            let motion = motion.map_err(fail)?;
            if !matches!(self.index, Index::Memory(_)) {
                return Err(fail("A cloud indexed in parts is moved in storage files."));
            }
            let Index::Memory(built) = std::mem::replace(&mut self.index, Index::Nothing) else {
                return Err(fail("No file is open."));
            };
            // The parts are freed as they are read, so a conversion that fails
            // half way leaves no index: the cloud must be opened again. (The
            // session checks the cloud's bounds first, so this does not happen.)
            let moved = register::rebuild_with(built, motion, &mut progress).map_err(|why| fail(format!("{why} Open the cloud again: its index was given up while it was being built.")))?;
            let points = moved.tree.total;
            self.moved = Some(scene::tree_to_bytes(&moved.tree));
            self.index = Index::Memory(moved);
            // Kept changes name the old index's parts.
            self.undo.clear();
            progress(1.0);
            return serde_json::to_string(&moved_outcome(&job, points)).map_err(fail);
        }
        let mut outcome = match job {
            Job::Undo { id } => {
                let at = self.undo.iter().position(|(n, _)| *n == id).ok_or_else(|| fail("That change is no longer kept: it was made before the cloud was opened again, or four changes ago."))?;
                match self.undo.remove(at).1 {
                    Kept::Classes(before) => Outcome { message: format!("Put back {} points.", before.len()), changes: before, ..Outcome::default() },
                    Kept::Colours(before) => {
                        let changed = self.write_colours(&before).map_err(fail)?;
                        Outcome { message: format!("Put back the colours of {} points.", before.len()), updated: before.len() as u64, changed, ..Outcome::default() }
                    }
                }
            }
            _ => match &self.index {
                Index::Memory(built) => analysis::run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut progress),
                Index::Large { store, tree, .. } => analysis::run(&job, &StoreCloud { store, tree }, &mut progress),
                Index::Nothing => Err("No file is open.".into()),
            }
            .map_err(fail)?,
        };
        if !outcome.changes.is_empty() {
            let undoing = matches!(job, Job::Undo { .. });
            let changes = std::mem::take(&mut outcome.changes);
            let keep = !undoing && changes.len() <= MOST_KEPT_CLASSES;
            let (before, updated) = self.write_classes(&changes, keep).map_err(fail)?;
            outcome.changed = changes.parts().collect();
            drop(changes);
            outcome.updated = updated as u64;
            outcome.classes_added = true;
            if !undoing {
                outcome.message.push_str(&self.kept_note("classes"));
                if keep {
                    self.next_undo = self.next_undo.wrapping_add(1);
                    self.undo.push((self.next_undo, Kept::Classes(before)));
                    if self.undo.len() > KEPT_CHANGES {
                        self.undo.remove(0);
                    }
                    outcome.undo = Some(self.next_undo);
                } else {
                    outcome.message.push_str(" Too many points changed to keep their old classes for undoing.");
                }
            }
        }
        progress(1.0);
        serde_json::to_string(&outcome).map_err(fail)
    }

    /// Colour every point from an orthophoto the page decoded (four bytes a
    /// pixel, row by row): each point takes the pixel under it, points outside
    /// keep their colour. The old colours are kept for undoing when they fit.
    pub fn colour(&mut self, spec: &str, rgba: &[u8], width: u32, height: u32, on_progress: &js_sys::Function) -> Result<String, JsValue> {
        use alidian_core::analysis::colour::{colour_points, Ortho, MOST_PIXELS};
        use alidian_core::analysis::{Job, Outcome};
        use alidian_core::cloud::Attrs;
        let job: Job = serde_json::from_str(spec).map_err(|e| fail(format!("That analysis could not be read: {e}")))?;
        let Job::Colour { world, image } = job else {
            return Err(fail("Only colouring takes an image."));
        };
        let pixels = u64::from(width) * u64::from(height);
        if pixels == 0 || pixels > MOST_PIXELS || rgba.len() as u64 != pixels * 4 {
            return Err(fail("The image did not decode to the size it says it has."));
        }
        let ortho = Ortho { width, height, rgba, world };
        let report = |value: f32| {
            let _ = on_progress.call1(&JsValue::NULL, &JsValue::from_f64(f64::from(value)));
        };
        let mut tally = Tally { keep: true, ..Tally::default() };
        let had = match &mut self.index {
            Index::Memory(built) => {
                let had = built.tree.attrs.contains(Attrs::RGB);
                let (origin, parts) = (built.tree.origin, built.chunks.len().max(1));
                for (node, points) in built.chunks.iter_mut().enumerate() {
                    tally.add(node as u32, colour_points(points, origin, &ortho));
                    report(node as f32 / parts as f32);
                }
                if tally.coloured > 0 {
                    built.tree.attrs.insert(Attrs::RGB);
                }
                had
            }
            Index::Large { store, tree, .. } => {
                let had = tree.attrs.contains(Attrs::RGB);
                let parts = tree.nodes.len().max(1);
                for (node, part) in tree.nodes.iter().enumerate() {
                    if part.count == 0 {
                        continue;
                    }
                    let key = node_key(node as u32);
                    let mut points = scene::decode_node(&store.get(&key).map_err(fail)?).map_err(fail)?;
                    let done = colour_points(&mut points, tree.origin, &ortho);
                    if !done.before.is_empty() {
                        store.put(&key, &scene::encode_node(&points)).map_err(fail)?;
                    }
                    tally.add(node as u32, done);
                    report(node as f32 / parts as f32);
                }
                if tally.coloured > 0 {
                    tree.attrs.insert(Attrs::RGB);
                }
                had
            }
            Index::Nothing => return Err(fail("No file is open.")),
        };
        let mut message = format!("Coloured {} points from {image}; {} lay outside it and keep their colour.", tally.coloured, tally.outside);
        let mut undo = None;
        if tally.changed_points > 0 {
            if tally.keep {
                self.next_undo = self.next_undo.wrapping_add(1);
                self.undo.push((self.next_undo, Kept::Colours(std::mem::take(&mut tally.kept))));
                if self.undo.len() > KEPT_CHANGES {
                    self.undo.remove(0);
                }
                undo = Some(self.next_undo);
            } else {
                message.push_str(" Too many points changed to keep their old colours for undoing.");
            }
            message.push_str(&self.kept_note("colours"));
            self.reseal().map_err(fail)?;
        }
        report(1.0);
        let outcome = Outcome { message, changed: tally.changed, updated: tally.changed_points as u64, undo, colours_added: !had && tally.coloured > 0, ..Outcome::default() };
        serde_json::to_string(&outcome).map_err(fail)
    }

    /// Put colours back, part by part; the parts changed are returned.
    fn write_colours(&mut self, changes: &[(u32, u32, [u8; 3])]) -> Result<Vec<u32>, String> {
        let mut by_node: std::collections::BTreeMap<u32, Vec<(u32, [u8; 3])>> = std::collections::BTreeMap::new();
        for &(node, at, c) in changes {
            by_node.entry(node).or_default().push((at, c));
        }
        let change = |points: &mut Points, list: &[(u32, [u8; 3])]| {
            if points.rgb.len() < points.len() {
                points.rgb.resize(points.len(), [0; 3]);
            }
            for &(at, c) in list {
                if let Some(slot) = points.rgb.get_mut(at as usize) {
                    *slot = c;
                }
            }
        };
        match &mut self.index {
            Index::Memory(built) => {
                for (node, list) in &by_node {
                    if let Some(points) = built.chunks.get_mut(*node as usize) {
                        change(points, list);
                    }
                }
            }
            Index::Large { store, .. } => {
                for (node, list) in &by_node {
                    let bytes = store.get(&node_key(*node)).map_err(|e| e.to_string())?;
                    let mut points = scene::decode_node(&bytes).map_err(|e| e.to_string())?;
                    change(&mut points, list);
                    store.put(&node_key(*node), &scene::encode_node(&points)).map_err(|e| e.to_string())?;
                }
            }
            Index::Nothing => return Err("No file is open.".into()),
        }
        self.reseal()?;
        Ok(by_node.into_keys().collect())
    }

    /// What a change to the points' classes or colours lasts for, said after it.
    fn kept_note(&self, what: &str) -> String {
        match (&self.index, self.moves) {
            (Index::Large { .. }, 0) => format!(" The new {what} are kept in this browser's index of the file, not in the file: export it as LAS to keep them."),
            _ => format!(" The new {what} last while the cloud is open: export it as LAS to keep them."),
        }
    }

    /// Seal a large cloud's own kept index after writing to it, so the next
    /// visit still opens it at once (a moved cloud's index is for this visit only).
    fn reseal(&mut self) -> Result<(), String> {
        if let (Index::Large { store, .. }, 0) = (&mut self.index, self.moves) {
            store.seal().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Give points new classes, part by part. Returns what each changed point
    /// had (when `keep`) and how many changed.
    fn write_classes(&mut self, changes: &alidian_core::analysis::ClassChanges, keep: bool) -> Result<(alidian_core::analysis::ClassChanges, usize), String> {
        let mut before = alidian_core::analysis::ClassChanges::default();
        let mut updated = 0usize;
        let mut change = |points: &mut Points, node: u32, places: &[u32], classes: &[u8]| {
            if points.class.len() < points.len() {
                points.class.resize(points.len(), 0);
            }
            for (&at, &class) in places.iter().zip(classes) {
                if let Some(slot) = points.class.get_mut(at as usize) {
                    if *slot != class {
                        if keep {
                            before.push(node, at, *slot);
                        }
                        *slot = class;
                        updated += 1;
                    }
                }
            }
        };
        match &mut self.index {
            Index::Memory(built) => {
                for (node, places, classes) in changes.each() {
                    if let Some(points) = built.chunks.get_mut(node as usize) {
                        change(points, node, places, classes);
                    }
                }
                built.tree.attrs.insert(alidian_core::cloud::Attrs::CLASS);
            }
            Index::Large { store, tree, .. } => {
                for (node, places, classes) in changes.each() {
                    let bytes = store.get(&node_key(node)).map_err(|e| e.to_string())?;
                    let mut points = scene::decode_node(&bytes).map_err(|e| e.to_string())?;
                    change(&mut points, node, places, classes);
                    store.put(&node_key(node), &scene::encode_node(&points)).map_err(|e| e.to_string())?;
                }
                tree.attrs.insert(alidian_core::cloud::Attrs::CLASS);
            }
            Index::Nothing => return Err("No file is open.".into()),
        }
        self.reseal()?;
        before.shrink();
        Ok((before, updated))
    }

    /// Write every point that passes the clips as a file of the given kind
    /// ("las", "ply", "pcd" or "xyz"). `clips` is the JSON from
    /// `Engine.clips_json`; `crs`, from `Engine.crs_export`, is the project's
    /// coordinate system: a LAS then says it (an OGC WKT record) in place of
    /// the file's own records. Empty, the file's records go through.
    pub fn export(&self, format: &str, clips: &str, painted: &[u8], crs: &str, on_progress: &js_sys::Function) -> Result<js_sys::Uint8Array, JsValue> {
        let records = if crs.is_empty() { self.crs.clone() } else { serde_json::from_str::<alidian_core::crs::Crs>(crs).map_err(|e| fail(format!("The project's coordinate system could not be read: {e}")))?.las_records() };
        let format = export::format_named(format).ok_or_else(|| fail(format!("There is no export format \"{format}\".")))?;
        let clips = export::clips_from_json(clips);
        let gathered: Vec<Points>;
        let (chunks, tree) = match &self.index {
            Index::Memory(built) => (&built.chunks[..], &built.tree),
            Index::Large { store, tree, .. } => {
                if tree.total > MAX_EXPORT {
                    return Err(fail(format!("Exports of more than {MAX_EXPORT} points are not possible yet. Clip the cloud to a smaller part and export that.")));
                }
                gathered = (0..tree.nodes.len() as u32).map(|id| store.get(&node_key(id)).and_then(|b| scene::decode_node(&b))).collect::<Result<_, _>>().map_err(fail)?;
                (&gathered[..], tree)
            }
            Index::Nothing => return Err(fail("No file is open.")),
        };
        let job = Job { chunks, origin: tree.origin, attrs: tree.attrs, clips: &clips, crs: &records, painted: (!painted.is_empty()).then_some(painted) };
        let mut last = -1.0_f32;
        let mut report = |value: f32| {
            if value - last >= 0.01 || value >= 1.0 {
                last = value;
                let _ = on_progress.call1(&JsValue::NULL, &JsValue::from_f64(f64::from(value)));
            }
        };
        let bytes = export::export(&job, format, &mut report).map_err(fail)?;
        Ok(js_sys::Uint8Array::from(&bytes[..]))
    }

    /// The file's coordinate system records as JSON, for `Engine.crs_file_records`.
    pub fn crs_records(&self) -> String {
        serde_json::to_string(&self.crs).unwrap_or_else(|_| "[]".into())
    }

    /// What the reader had to say about the file.
    pub fn warnings(&self) -> Vec<String> {
        match &self.index {
            Index::Memory(built) => built.info.warnings.clone(),
            Index::Large { warnings, .. } => warnings.clone(),
            Index::Nothing => Vec::new(),
        }
    }

    pub fn points(&self) -> f64 {
        match &self.index {
            Index::Memory(built) => built.tree.total as f64,
            Index::Large { tree, .. } => tree.total as f64,
            Index::Nothing => 0.0,
        }
    }

    pub fn format(&self) -> String {
        self.format.to_string()
    }

    /// What is said beside a finished export of the given kind.
    pub fn export_note(&self, format: &str) -> String {
        export::format_named(format).map_or("saved", export::note).to_string()
    }

    /// How a text file's columns were read, as JSON for `Engine.job_layout`; none for other files.
    pub fn layout(&self) -> Option<String> {
        self.layout.as_ref().and_then(|l| serde_json::to_string(l).ok())
    }

    /// How the file was indexed, said beside it when it is ready.
    pub fn note(&self) -> String {
        self.note.clone()
    }
}
