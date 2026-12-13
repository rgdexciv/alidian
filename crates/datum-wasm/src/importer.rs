//! Reads a dropped file and indexes it. Runs in a worker with its own copy
//! of the engine, so a huge or damaged file cannot stall or take down the
//! view.

use crate::jsfile::JsFile;
use datum_core::export::{self, Job};
use datum_core::io::{self, OpenOpts};
use datum_core::octree::{self, BuildOpts, Built};
use datum_core::scene;
use std::io::{Read, Seek, SeekFrom};
use wasm_bindgen::prelude::*;

/// Largest cloud the in-memory indexer takes on. Beyond this the worker
/// would run out of memory before finishing.
const MAX_POINTS: u64 = 30_000_000;

#[wasm_bindgen]
pub struct Importer {
    file: web_sys::File,
    built: Option<Built>,
    format: &'static str,
}

fn fail(message: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&message.to_string()).into()
}

#[wasm_bindgen]
impl Importer {
    #[wasm_bindgen(constructor)]
    pub fn new(file: web_sys::File) -> Importer {
        Importer { file, built: None, format: "" }
    }

    /// Read and index the file, calling `on_progress` with values from 0 to
    /// 1. Returns the tree as bytes for `Engine.scene_open`.
    pub fn run(&mut self, on_progress: &js_sys::Function) -> Result<js_sys::Uint8Array, JsValue> {
        let name = self.file.name();
        let mut file = JsFile::new(self.file.clone()).map_err(|e| fail(format!("The file could not be read: {e}.")))?;
        let mut head = [0u8; 512];
        let got = file.read(&mut head).map_err(|e| fail(format!("The file could not be read: {e}.")))?;
        file.seek(SeekFrom::Start(0)).map_err(fail)?;
        let format = io::sniff(&head[..got], &name).ok_or_else(|| fail("This kind of file is not supported. Datum opens LAS, LAZ, PLY, PCD, E57 and text point files (XYZ, TXT, CSV, PTS)."))?;
        self.format = format.name();

        let mut source = io::open(Box::new(file), format, &OpenOpts::default()).map_err(fail)?;
        if let Some(count) = source.info().count.filter(|n| *n > MAX_POINTS) {
            return Err(fail(format!(
                "This file holds {count} points. Files over {MAX_POINTS} points need the large-file path, which is not built yet."
            )));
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
        self.built = Some(built);
        Ok(js_sys::Uint8Array::from(&tree[..]))
    }

    /// The points of one node, as bytes for `Engine.node_load`.
    pub fn node(&self, id: u32) -> Result<js_sys::Uint8Array, JsValue> {
        let chunk = self.built.as_ref().and_then(|b| b.chunks.get(id as usize)).ok_or_else(|| fail(format!("There is no node {id}.")))?;
        Ok(js_sys::Uint8Array::from(&scene::encode_node(chunk)[..]))
    }

    /// Write every point that passes the clips as a file of the given kind
    /// ("las", "ply", "pcd" or "xyz"). `clips` is the JSON from
    /// `Engine.clips_json`.
    pub fn export(&self, format: &str, clips: &str, on_progress: &js_sys::Function) -> Result<js_sys::Uint8Array, JsValue> {
        let built = self.built.as_ref().ok_or_else(|| fail("No file is open."))?;
        let format = export::format_named(format).ok_or_else(|| fail(format!("There is no export format \"{format}\".")))?;
        let clips = export::clips_from_json(clips);
        let job = Job { chunks: &built.chunks, origin: built.tree.origin, attrs: built.tree.attrs, clips: &clips };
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

    /// What the reader had to say about the file.
    pub fn warnings(&self) -> Vec<String> {
        self.built.as_ref().map(|b| b.info.warnings.clone()).unwrap_or_default()
    }

    pub fn points(&self) -> f64 {
        self.built.as_ref().map_or(0.0, |b| b.tree.total as f64)
    }

    pub fn format(&self) -> String {
        self.format.to_string()
    }
}
