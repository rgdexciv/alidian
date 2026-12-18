//! Analyses over whole clouds, the shared model of the civil blocks: what a
//! job asks for, what it reads (every point of a cloud, in chunks), and what
//! comes back (point updates, grids, tables, a transform, a message).

pub mod grid;
pub mod near;
pub mod session;

pub use grid::{Grid, GridStats};
pub use near::Near;

use crate::cloud::Points;
use glam::DVec3;
use crate::octree::Octree;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A run of a cloud's points as an analysis reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
    /// The part of the cloud it is.
    pub node: u32,
    /// World coordinates.
    pub world: Vec<[f64; 3]>,
    pub class: Vec<u8>,
    pub intensity: Vec<u16>,
    pub rgb: Vec<[u8; 3]>,
    /// Each point's place in its source, counting from zero.
    pub index: Vec<u32>,
}

/// Every point of a cloud, handed over a chunk at a time.
pub trait Cloud {
    /// How many points the cloud has.
    fn count(&self) -> u64;
    /// Hand each chunk to `each`; stops early when it returns false.
    fn each(&self, each: &mut dyn FnMut(&Chunk) -> bool);
    /// Hand over the chunks that may hold points within the box `lo`..`hi`
    /// (more may come: the caller keeps to the box).
    fn each_in(&self, _lo: [f64; 3], _hi: [f64; 3], each: &mut dyn FnMut(&Chunk) -> bool) {
        self.each(each);
    }
    /// The cloud's box in world coordinates; `None` when it has no points.
    fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        self.each(&mut |c| {
            for w in &c.world {
                for k in 0..3 {
                    lo[k] = lo[k].min(w[k]);
                    hi[k] = hi[k].max(w[k]);
                }
            }
            true
        });
        (lo[0] <= hi[0]).then_some((lo, hi))
    }
}

/// A cloud held in memory as its index's chunks, with its tree when known
/// (so a region is read part by part, not whole).
pub struct MemoryCloud<'a> {
    pub origin: [f64; 3],
    pub chunks: &'a [Points],
    pub tree: Option<&'a Octree>,
}

impl<'a> MemoryCloud<'a> {
    pub fn new(tree: &'a Octree, chunks: &'a [Points]) -> MemoryCloud<'a> {
        MemoryCloud { origin: tree.origin, chunks, tree: Some(tree) }
    }
}

/// Whether a part's cube (relative to `origin`) meets a box in world coordinates.
pub fn part_meets(origin: [f64; 3], node: &crate::octree::Node, lo: [f64; 3], hi: [f64; 3]) -> bool {
    (0..3).all(|k| {
        let a = origin[k] + f64::from(node.min[k]);
        let b = a + f64::from(node.size);
        a <= hi[k] && b >= lo[k]
    })
}

/// A chunk of points made from a stored part.
pub fn chunk_of(origin: [f64; 3], node: u32, points: &Points) -> Chunk {
    Chunk {
        node,
        world: points.pos.iter().map(|p| [origin[0] + f64::from(p[0]), origin[1] + f64::from(p[1]), origin[2] + f64::from(p[2])]).collect(),
        class: points.class.clone(),
        intensity: points.intensity.clone(),
        rgb: points.rgb.clone(),
        index: points.index.clone(),
    }
}

impl Cloud for MemoryCloud<'_> {
    fn count(&self) -> u64 {
        self.chunks.iter().map(|c| c.len() as u64).sum()
    }

    fn each(&self, each: &mut dyn FnMut(&Chunk) -> bool) {
        for (node, points) in self.chunks.iter().enumerate() {
            if !each(&chunk_of(self.origin, node as u32, points)) {
                return;
            }
        }
    }

    fn each_in(&self, lo: [f64; 3], hi: [f64; 3], each: &mut dyn FnMut(&Chunk) -> bool) {
        for (node, points) in self.chunks.iter().enumerate() {
            let meets = self.tree.and_then(|t| t.nodes.get(node)).is_none_or(|n| part_meets(self.origin, n, lo, hi));
            if meets && !points.pos.is_empty() && !each(&chunk_of(self.origin, node as u32, points)) {
                return;
            }
        }
    }

    fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        match self.tree {
            Some(t) if t.total > 0 => Some(([0, 1, 2].map(|k| t.origin[k] + f64::from(t.min[k])), [0, 1, 2].map(|k| t.origin[k] + f64::from(t.max[k])))),
            Some(_) => None,
            None => {
                let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
                self.each(&mut |c| {
                    for w in &c.world {
                        for k in 0..3 {
                            lo[k] = lo[k].min(w[k]);
                            hi[k] = hi[k].max(w[k]);
                        }
                    }
                    true
                });
                (lo[0] <= hi[0]).then_some((lo, hi))
            }
        }
    }
}

/// Analyses that look at neighbours work a tile of the plan at a time, this wide in metres.
pub(crate) const TILE: f64 = 25.0;

/// The points of one tile and its margin: where each is, and which are the tile's own.
pub(crate) struct Tile {
    pub world: Vec<DVec3>,
    /// Part and place of each point.
    pub at: Vec<(u32, u32)>,
    /// Whether the point is the tile's own, not its margin's.
    pub own: Vec<bool>,
    pub class: Vec<u8>,
}

/// The points of a tile of the plan (`lo`..`hi`) and of a margin round it.
pub(crate) fn gather(cloud: &dyn Cloud, lo: [f64; 2], hi: [f64; 2], margin: f64) -> Tile {
    let (glo, ghi) = ([lo[0] - margin, lo[1] - margin, f64::MIN], [hi[0] + margin, hi[1] + margin, f64::MAX]);
    let mut t = Tile { world: Vec::new(), at: Vec::new(), own: Vec::new(), class: Vec::new() };
    cloud.each_in(glo, ghi, &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if w[0] < glo[0] || w[1] < glo[1] || w[0] >= ghi[0] || w[1] >= ghi[1] || !w.iter().all(|v| v.is_finite()) {
                continue;
            }
            t.world.push(DVec3::from(*w));
            t.at.push((c.node, i as u32));
            t.own.push(w[0] >= lo[0] && w[1] >= lo[1] && w[0] < hi[0] && w[1] < hi[1]);
            t.class.push(c.class.get(i).copied().unwrap_or(0));
        }
        true
    });
    t
}

/// The tiles of the plan that hold points: a pass over the cloud, so a
/// stray point far away adds one tile, not every tile between.
pub(crate) fn occupied_tiles(cloud: &dyn Cloud) -> Vec<([f64; 2], [f64; 2])> {
    let Some((lo, _)) = cloud.bounds() else {
        return Vec::new();
    };
    let mut keys = std::collections::BTreeSet::new();
    cloud.each(&mut |c| {
        for w in &c.world {
            if w.iter().all(|v| v.is_finite()) {
                keys.insert((((w[1] - lo[1]) / TILE).floor() as i64, ((w[0] - lo[0]) / TILE).floor() as i64));
            }
        }
        keys.len() < 4_000_000
    });
    keys.into_iter()
        .map(|(r, c)| {
            let (x0, y0) = (lo[0] + c as f64 * TILE, lo[1] + r as f64 * TILE);
            ([x0, y0], [x0 + TILE, y0 + TILE])
        })
        .collect()
}

/// An analysis to run over a whole cloud, with its settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Job {
    /// How many points each class has.
    Summary,
    /// Points far from their neighbours become low noise (class 7).
    Denoise {
        /// Neighbours each point is measured against.
        #[serde(default = "eight")]
        k: usize,
        /// How many standard deviations past the mean is noise.
        #[serde(default = "two_and_a_half")]
        sigma: f64,
        /// Points with fewer than two neighbours this close are noise, in metres.
        #[serde(default = "one")]
        radius: f64,
    },
    /// Put back the points a change the worker keeps under `id` replaced.
    Undo { id: u32 },
    /// Ground by a progressive morphological filter, then vegetation by
    /// height above it and buildings by their flat shapes.
    /// One point a voxel of the cloud, for another cloud to register onto.
    Sample {
        #[serde(default = "half")]
        voxel: f64,
        #[serde(default = "most_sample")]
        most: usize,
    },
    /// The move that brings this cloud onto another, whose sample is `fixed`.
    Register {
        #[serde(default)]
        fixed: Vec<[f64; 3]>,
        #[serde(default = "half")]
        voxel: f64,
    },
    /// Move the cloud: its worker builds its index again (column-major 4x4).
    Move { transform: [f64; 16] },
    /// A move solved from control points (with scale, or a turn and shift only).
    Georef { scale: bool },
    /// Convert the cloud from one coordinate system to another: its worker
    /// builds its index again, as for a move.
    Convert { from: crate::crs::Crs, to: crate::crs::Crs },
    /// A DTM from the ground points, with drawn breaklines burned in and
    /// gaps filled up to `fill` metres.
    Dtm {
        #[serde(default = "one")]
        cell: f64,
        #[serde(default = "ten")]
        fill: f64,
        #[serde(default)]
        breaklines: Vec<Vec<[f64; 3]>>,
    },
    /// The cloud's points near a line, as distance along against height.
    Profile {
        line: Vec<[f64; 3]>,
        #[serde(default = "one")]
        width: f64,
    },
    /// Sections across a line (made in the engine from a grid).
    Sections {
        line: Vec<[f64; 3]>,
        every: f64,
        width: f64,
    },
    /// A volume within polygons, against a level or (no level) another surface.
    Volume { level: Option<f64> },
    /// Stockpiles within polygons, above bases fitted to their edges.
    Stockpiles,
    /// One surface minus another, slope and aspect, drainage, a flood: grids from grids.
    CutFill,
    Slope,
    Drainage { threshold: usize },
    Flood { level: f64 },
    /// Two surfaces read at every Point mark: settlement and heave.
    Change,
    /// The lean of a column of points in an upright box.
    Verticality { name: String, center: [f64; 3], size: [f64; 3], yaw: f64 },
    /// A floor's plane, deviations and F-numbers inside a polygon.
    Flatness { name: String, polygon: Vec<[f64; 2]> },
    /// The nearest points to a drawn line, and its height above a DTM.
    Clearance {
        name: String,
        line: Vec<[f64; 3]>,
        reach: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ground: Option<Grid>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        ground_label: String,
        /// Wires and towers (classes 13 to 16) counted in; else left out, and said.
        #[serde(default)]
        wires: bool,
    },
    /// A tunnel's overbreak against its design radius, section by section.
    Overbreak { name: String, line: Vec<[f64; 3]>, radius: f64, every: f64, slab: f64 },
    /// A road's cross-fall, ruts and roughness from a surface grid (in the engine).
    Pavement { line: Vec<[f64; 3]>, every: f64, width: f64 },
    /// Curbs traced where a surface steps (in the engine).
    Curbs { low: f64, high: f64 },
    /// Wires hanging in a zone, fitted as catenaries.
    Wires {
        name: String,
        polygon: Vec<[f64; 2]>,
        above: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ground: Option<Grid>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        ground_label: String,
    },
    /// The voxels a cloud fills, for change detection.
    Occupancy { voxel: f64 },
    /// A cloud against another's occupancy: what changed, as boxes of the kind `found`.
    Compare {
        name: String,
        other_name: String,
        found: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        other: Option<track::Occupancy>,
        #[serde(default)]
        own: bool,
    },
    /// Two scans compared (the chain's result, made in the engine).
    ChangeDetect { earlier: String, later: String, tolerance: f64 },
    /// The share of a design surface a scan reaches, zone by zone.
    Progress {
        zones: Vec<(String, Vec<[f64; 2]>)>,
        tolerance: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        surface: Option<Grid>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        label: String,
    },
    /// Planes of buildings in a zone: walls, floors and roofs.
    Planes { name: String, polygon: Vec<[f64; 2]>, least: usize },
    /// Poles, signs and trees standing in a zone, as boxes.
    Inventory {
        name: String,
        polygon: Vec<[f64; 2]>,
        above: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ground: Option<Grid>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        ground_label: String,
    },
    /// What stands too high inside a zone, as boxes.
    Encroachment {
        name: String,
        polygon: Vec<[f64; 2]>,
        above: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ground: Option<Grid>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        ground_label: String,
    },
    /// Each point's signed distance to a reference, with figures and a histogram.
    Deviation {
        against: inspect::Reference,
        tolerance: f64,
        /// The grid of a grid reference, sent along by the engine.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        surface: Option<Grid>,
        /// The grid's name, for the message.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        label: String,
    },
    /// A DSM: the highest point a cell, noise left out.
    Dsm {
        #[serde(default = "one")]
        cell: f64,
    },
    /// Colour each point from an orthophoto: the image the page hands the
    /// worker, placed by its world file's six numbers.
    Colour { world: [f64; 6], image: String },
    Classify {
        /// The ground grid's cell, in metres.
        #[serde(default = "one")]
        cell: f64,
        /// How steep the ground may be, as rise over run.
        #[serde(default = "three_tenths")]
        slope: f64,
        /// The widest window the filter opens with, in metres (wider than the largest building).
        #[serde(default = "thirty_three")]
        window: f64,
        /// Points this close above the ground are ground, in metres.
        #[serde(default = "three_tenths")]
        tolerance: f64,
    },
    /// A question asked of the cloud: answered with numbers, kept by no result.
    Query { ask: query::Ask },
    /// The points inside a place, to paint: their places in the source.
    Inside {
        ask: query::Ask,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        classes: Option<Vec<u8>>,
    },
}

fn ten() -> f64 {
    10.0
}

fn half() -> f64 {
    0.5
}

fn most_sample() -> usize {
    register::MOST_SAMPLE
}

fn three_tenths() -> f64 {
    0.3
}

fn thirty_three() -> f64 {
    33.0
}

fn eight() -> usize {
    8
}

fn two_and_a_half() -> f64 {
    2.5
}

fn one() -> f64 {
    1.0
}

impl Job {
    pub fn title(&self) -> &'static str {
        match self {
            Job::Summary => "Points by class",
            Job::Denoise { .. } => "Denoise",
            Job::Undo { .. } => "Undo",
            Job::Classify { .. } => "Classify",
            Job::Sample { .. } => "Sample",
            Job::Register { .. } => "Registration",
            Job::Move { .. } => "Move",
            Job::Georef { .. } => "Georeference",
            Job::Convert { .. } => "Conversion",
            Job::Colour { .. } => "Colour",
            Job::Dtm { .. } => "DTM",
            Job::Dsm { .. } => "DSM",
            Job::Profile { .. } => "Profile",
            Job::Sections { .. } => "Sections",
            Job::Volume { .. } => "Volume",
            Job::Stockpiles => "Stockpiles",
            Job::CutFill => "Cut/fill",
            Job::Slope => "Slope",
            Job::Drainage { .. } => "Drainage",
            Job::Flood { .. } => "Flood",
            Job::Deviation { .. } => "Deviation",
            Job::Change => "Change at marks",
            Job::Verticality { .. } => "Verticality",
            Job::Flatness { .. } => "Flatness",
            Job::Clearance { .. } => "Clearance",
            Job::Overbreak { .. } => "Overbreak",
            Job::Pavement { .. } => "Pavement",
            Job::Encroachment { .. } => "Encroachment",
            Job::Inventory { .. } => "Inventory",
            Job::Curbs { .. } => "Curbs",
            Job::Wires { .. } => "Wires",
            Job::Planes { .. } => "Planes",
            Job::Progress { .. } => "Progress",
            Job::Occupancy { .. } => "Occupancy",
            Job::Compare { .. } => "Comparison",
            Job::ChangeDetect { .. } => "Change detection",
            Job::Query { .. } => "Query",
            Job::Inside { .. } => "Painting",
        }
    }

    /// The job as a result keeps it: without the other cloud's points.
    pub fn light(&self) -> Job {
        match self {
            Job::Register { voxel, .. } => Job::Register { fixed: Vec::new(), voxel: *voxel },
            Job::Deviation { against, tolerance, label, .. } => Job::Deviation { against: against.clone(), tolerance: *tolerance, surface: None, label: label.clone() },
            Job::Clearance { name, line, reach, ground_label, wires, .. } => Job::Clearance { name: name.clone(), line: line.clone(), reach: *reach, ground: None, ground_label: ground_label.clone(), wires: *wires },
            Job::Encroachment { name, polygon, above, ground_label, .. } => Job::Encroachment { name: name.clone(), polygon: polygon.clone(), above: *above, ground: None, ground_label: ground_label.clone() },
            Job::Inventory { name, polygon, above, ground_label, .. } => Job::Inventory { name: name.clone(), polygon: polygon.clone(), above: *above, ground: None, ground_label: ground_label.clone() },
            Job::Compare { name, other_name, found, own, .. } => Job::Compare { name: name.clone(), other_name: other_name.clone(), found: found.clone(), other: None, own: *own },
            Job::Progress { zones, tolerance, label, .. } => Job::Progress { zones: zones.clone(), tolerance: *tolerance, surface: None, label: label.clone() },
            Job::Wires { name, polygon, above, ground_label, .. } => Job::Wires { name: name.clone(), polygon: polygon.clone(), above: *above, ground: None, ground_label: ground_label.clone() },
            other => other.clone(),
        }
    }
}

/// New classes for points, kept by part: for each part, the places of its
/// changed points and their classes (five bytes a change).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClassChanges {
    parts: Vec<(u32, Vec<u32>, Vec<u8>)>,
    slot: BTreeMap<u32, usize>,
    count: usize,
}

impl ClassChanges {
    pub fn push(&mut self, part: u32, at: u32, class: u8) {
        let k = *self.slot.entry(part).or_insert_with(|| {
            self.parts.push((part, Vec::new(), Vec::new()));
            self.parts.len() - 1
        });
        if let Some((_, places, classes)) = self.parts.get_mut(k) {
            places.push(at);
            classes.push(class);
            self.count += 1;
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The parts changed, each once.
    pub fn parts(&self) -> impl Iterator<Item = u32> + '_ {
        self.parts.iter().map(|(p, _, _)| *p)
    }

    /// Each part with its changed places and their classes.
    pub fn each(&self) -> impl Iterator<Item = (u32, &[u32], &[u8])> + '_ {
        self.parts.iter().map(|(p, a, c)| (*p, a.as_slice(), c.as_slice()))
    }

    /// The bytes the changes take.
    pub fn bytes(&self) -> usize {
        self.parts.iter().map(|(_, a, c)| a.capacity() * 4 + c.capacity() + 16).sum()
    }

    /// Give back room the lists grew into.
    pub fn shrink(&mut self) {
        for (_, a, c) in &mut self.parts {
            a.shrink_to_fit();
            c.shrink_to_fit();
        }
    }
}

/// Clouds larger than this are not changed point by point in one go: their
/// changes would not fit in a worker's memory.
pub const MOST_CHANGED: u64 = 60_000_000;

/// A grid an analysis made, with its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedGrid {
    pub name: String,
    pub grid: Grid,
}

/// A table of results, as text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// What an analysis gives back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub message: String,
    /// The parts of the cloud whose points changed.
    pub changed: Vec<u32>,
    /// How many points changed.
    pub updated: u64,
    /// The number the worker keeps the change under, to undo it.
    pub undo: Option<u32>,
    pub tables: Vec<Table>,
    /// A move to apply to the cloud (column-major 4x4), when the analysis finds one.
    pub transform: Option<[f64; 16]>,
    /// The cloud has classes now, where it had none.
    pub classes_added: bool,
    /// The cloud has colours now, where it had none.
    pub colours_added: bool,
    /// A sample of the cloud's points, for another cloud's registration.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f64; 3]>,
    /// Grids the analysis made (a DTM, a DSM).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<NamedGrid>,
    /// Charts the analysis made.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub charts: Vec<chart::Chart>,
    /// What deviations were measured from, as resolved (a fitted plane).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reference: Option<inspect::Reference>,
    /// Boxes to draw round what was found (encroachments, poles, trees).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<inspect::FoundBox>,
    /// Lines and polygons found (wires, walls), to draw.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<extract::FoundShape>,
    /// A cloud's occupancy, for change detection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub occupancy: Option<track::Occupancy>,
    /// A comparison's points unchanged, changed, not covered, and its clusters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<[u64; 4]>,
    /// A query's answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<serde_json::Value>,
    /// The points inside a place, as runs of [first, how many] in source order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inside: Vec<[u32; 2]>,
    /// New classes, by part. Applied by the worker, not sent.
    #[serde(skip)]
    pub changes: ClassChanges,
}

/// The ASPRS name of a LAS class.
pub fn class_name(class: u8) -> String {
    let name = match class {
        0 => "Never classified",
        1 => "Unclassified",
        2 => "Ground",
        3 => "Low vegetation",
        4 => "Medium vegetation",
        5 => "High vegetation",
        6 => "Building",
        7 => "Low noise",
        9 => "Water",
        10 => "Rail",
        11 => "Road surface",
        13 => "Wire guard",
        14 => "Wire conductor",
        15 => "Transmission tower",
        16 => "Wire connector",
        17 => "Bridge deck",
        18 => "High noise",
        _ => return format!("{class} Class {class}"),
    };
    format!("{class} {name}")
}

/// Run an analysis over a cloud. Point changes come back in `Outcome::classes`
/// for the cloud's owner to write.
pub fn run(job: &Job, cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if matches!(job, Job::Denoise { .. } | Job::Classify { .. }) && cloud.count() > MOST_CHANGED {
        return Err(format!(
            "{} works on clouds of at most {} million points at a time; this one has {:.0} million. Clip it, or split it into parts, first.",
            job.title(),
            MOST_CHANGED / 1_000_000,
            cloud.count() as f64 / 1e6
        ));
    }
    match job {
        Job::Summary => Ok(summary(cloud, progress)),
        Job::Denoise { k, sigma, radius } => denoise::denoise(cloud, *k, *sigma, *radius, progress),
        Job::Undo { .. } => Err("Undoing a change is done by the cloud's worker, which keeps it.".into()),
        Job::Classify { cell, slope, window, tolerance } => classify::classify(cloud, *cell, *slope, *window, *tolerance, progress),
        Job::Sample { voxel, most } => register::sample_job(cloud, *voxel, *most, progress),
        Job::Register { fixed, voxel } => register::register(cloud, fixed, *voxel, progress),
        Job::Move { .. } => Err("Moving a cloud is done by its worker, which builds its index again.".into()),
        Job::Georef { .. } => Err("Georeferencing is solved from control points, not run over the cloud.".into()),
        Job::Convert { .. } => Err("Converting a cloud is done by its worker, which builds its index again.".into()),
        Job::Colour { .. } => Err("Colouring needs its image, which the cloud's worker is handed.".into()),
        Job::Dtm { cell, fill, breaklines } => terrain::dtm(cloud, *cell, *fill, breaklines, progress),
        Job::Dsm { cell } => terrain::dsm(cloud, *cell, progress),
        Job::Profile { line, width } => chart::near_line(cloud, line, *width, progress),
        Job::Deviation { against, tolerance, surface, label } => inspect::deviation(cloud, against, *tolerance, surface.as_ref(), label, progress),
        Job::Verticality { name, center, size, yaw } => inspect::verticality(cloud, name, *center, *size, *yaw, progress),
        Job::Flatness { name, polygon } => inspect::flatness(cloud, name, polygon, progress),
        Job::Clearance { name, line, reach, ground, ground_label, wires } => inspect::clearance(cloud, name, line, *reach, ground.as_ref(), ground_label, *wires, progress),
        Job::Overbreak { name, line, radius, every, slab } => inspect::overbreak(cloud, name, line, *radius, *every, *slab, progress),
        Job::Encroachment { name, polygon, above, ground, ground_label } => inspect::encroachment(cloud, name, polygon, *above, ground.as_ref(), ground_label, progress),
        Job::Inventory { name, polygon, above, ground, ground_label } => extract::inventory(cloud, name, polygon, *above, ground.as_ref(), ground_label, progress),
        Job::Wires { name, polygon, above, ground, ground_label } => extract::wires(cloud, name, polygon, *above, ground.as_ref(), ground_label, progress),
        Job::Planes { name, polygon, least } => extract::planes(cloud, name, polygon, *least, progress),
        Job::Progress { zones, tolerance, surface, label } => track::progress(cloud, zones, *tolerance, surface.as_ref(), label, progress),
        Job::Occupancy { voxel } => track::occupancy(cloud, *voxel, progress).map(|o| Outcome { message: format!("{} voxels filled.", o.filled.len()), occupancy: Some(o), ..Outcome::default() }),
        Job::Compare { name, other_name, found, other, own } => track::compare(cloud, name, other_name, found, other.as_ref(), *own, progress),
        Job::Inside { ask, classes } => query::inside(ask, classes.as_deref(), query::MOST_PAINTED, cloud, progress).map(|found| Outcome { message: format!("{} points inside.", found.len()), inside: query::runs(&found), ..Outcome::default() }),
        Job::Query { ask } => query::answer(ask, cloud, progress).map(|answer| Outcome { message: "Answered.".into(), answer: Some(answer), ..Outcome::default() }),
        Job::Sections { .. } | Job::Volume { .. } | Job::Stockpiles | Job::CutFill | Job::Slope | Job::Drainage { .. } | Job::Flood { .. } | Job::Change | Job::Pavement { .. } | Job::Curbs { .. } | Job::ChangeDetect { .. } => Err("This is worked out from a grid, in the engine.".into()),
    }
}

fn summary(cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Outcome {
    let total = cloud.count().max(1);
    let mut counts: BTreeMap<u8, u64> = BTreeMap::new();
    let mut seen = 0u64;
    cloud.each(&mut |c| {
        for i in 0..c.world.len() {
            *counts.entry(c.class.get(i).copied().unwrap_or(0)).or_default() += 1;
        }
        seen += c.world.len() as u64;
        progress((seen as f32 / total as f32).min(1.0));
        true
    });
    let rows = counts.iter().map(|(class, n)| vec![class_name(*class), n.to_string(), format!("{:.1}%", *n as f64 * 100.0 / seen.max(1) as f64)]).collect();
    Outcome { message: format!("{seen} points in {} classes.", counts.len()), tables: vec![Table { title: "Points by class".into(), columns: vec!["Class".into(), "Points".into(), "Share".into()], rows }], ..Outcome::default() }
}

pub mod chart;
pub mod classify;
pub mod colour;
pub mod contour;
pub mod denoise;
pub mod drainage;
pub mod edges;
pub mod georef;
pub mod lines;
pub mod panels;
pub mod engineering;
pub mod extract;
pub mod extraction;
pub mod inspect;
pub mod inspection;
pub mod pavement;
pub mod query;
pub mod track;
pub mod tracking;
pub mod register;
pub mod slope;
pub mod surface;
pub mod terrain;
pub mod volume;
