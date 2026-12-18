//! Reads a recording folder (KITTI, nuScenes) in a worker and indexes its
//! frames one at a time, when the view asks for them.

use alidian_core::io::{IoError, MemSource};
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::scene;
use alidian_core::sequence::{self, list_paths, Folder, Sequence};
use serde_json::json;
use std::collections::{BTreeMap, HashMap, VecDeque};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{File, FileReaderSync};

/// Frames kept indexed, so their nodes can be served again without reading.
const KEEP: usize = 64;

fn fail(message: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&message.to_string()).into()
}

/// The files of a dropped or chosen folder, by their paths within it.
struct JsFolder {
    files: BTreeMap<String, File>,
    reader: FileReaderSync,
}

impl Folder for JsFolder {
    fn read(&self, path: &str) -> Result<Vec<u8>, IoError> {
        let file = self.files.get(path).ok_or_else(|| IoError::Format(format!("The folder has no file \"{path}\".")))?;
        let buffer = self.reader.read_as_array_buffer(file).map_err(|_| IoError::Io(format!("\"{path}\" could not be read; it may have been moved or deleted.")))?;
        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }

    fn list(&self, dir: &str) -> Vec<String> {
        list_paths(self.files.keys().map(String::as_str), dir)
    }
}

#[wasm_bindgen]
pub struct Sequencer {
    folder: JsFolder,
    seq: Sequence,
    built: HashMap<u32, Built>,
    order: VecDeque<u32>,
}

#[wasm_bindgen]
impl Sequencer {
    /// Open the recording made of `files`, each at the matching place in
    /// `paths` within the folder.
    #[wasm_bindgen(constructor)]
    pub fn new(files: js_sys::Array, paths: Vec<String>) -> Result<Sequencer, JsValue> {
        let reader = FileReaderSync::new().map_err(|_| fail("Folders can only be read from a worker."))?;
        let mut map = BTreeMap::new();
        for (file, path) in files.iter().zip(paths) {
            if let Ok(file) = file.dyn_into::<File>() {
                map.insert(path.trim_start_matches('/').to_string(), file);
            }
        }
        let folder = JsFolder { files: map, reader };
        let seq = sequence::open(&folder).map_err(fail)?;
        Ok(Sequencer { folder, seq, built: HashMap::new(), order: VecDeque::new() })
    }

    /// What the recording holds, as JSON for `Engine.recording_open`.
    pub fn info(&self) -> String {
        let positions: Vec<[f64; 3]> = self.seq.frames.iter().map(|f| f.pose.map_or([0.0; 3], |p| p.w_axis.truncate().to_array())).collect();
        json!({
            "name": self.seq.name,
            "kind": self.seq.kind.title(),
            "has_poses": self.seq.has_poses,
            "times": self.seq.frames.iter().map(|f| f.time).collect::<Vec<_>>(),
            "positions": positions,
            "cameras": self.seq.cameras.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
            "camera_data": self.seq.cameras.iter().map(|c| json!({ "name": c.name, "intrinsic": c.intrinsic, "from_lidar": c.from_lidar.to_cols_array(), "to_reference": c.to_reference.to_cols_array() })).collect::<Vec<_>>(),
            "poses": self.seq.frames.iter().map(|f| f.pose.map(|p| p.to_cols_array().to_vec())).collect::<Vec<_>>(),
            "images": self.seq.frames.iter().map(|f| f.images.iter().map(|i| json!({ "camera": i.camera, "path": i.path })).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "tokens": self.seq.frames.iter().map(|f| f.token.clone()).collect::<Vec<_>>(),
            "global": self.seq.global.map(|m| m.to_cols_array().to_vec()),
            // Each sweep's file name without folder or extension, for label files named like the frames.
            "names": self.seq.frames.iter().map(|f| {
                let file = f.points.rsplit(['/', '\\']).next().unwrap_or("");
                file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_string()
            }).collect::<Vec<_>>(),
        })
        .to_string()
    }

    /// Read and index frame `index`; its tree as bytes for `Engine.frame_ready`.
    pub fn frame(&mut self, index: u32) -> Result<js_sys::Uint8Array, JsValue> {
        let built = self.built_frame(index)?;
        Ok(js_sys::Uint8Array::from(&scene::tree_to_bytes(&built.tree)[..]))
    }

    /// The points of one node of a frame, as bytes for `Engine.node_load`.
    pub fn node(&mut self, index: u32, id: u32) -> Result<js_sys::Uint8Array, JsValue> {
        let built = self.built_frame(index)?;
        let chunk = built.chunks.get(id as usize).ok_or_else(|| fail(format!("Frame {} has no node {id}.", index + 1)))?;
        Ok(js_sys::Uint8Array::from(&scene::encode_node(chunk)[..]))
    }
}

impl Sequencer {
    /// A frame's index, made when first wanted and kept for a while.
    fn built_frame(&mut self, index: u32) -> Result<&Built, JsValue> {
        if !self.built.contains_key(&index) {
            // Frames with positions are laid in the first frame's place, so they line up.
            let points = self.seq.points(&self.folder, index as usize, self.seq.has_poses).map_err(fail)?;
            let pos = points.pos.iter().map(|p| p.map(f64::from)).collect();
            let mut source = MemSource::new(pos).with_intensity(points.intensity);
            let built = octree::build(&mut source, &BuildOpts::default(), &mut |_| {}).map_err(fail)?;
            self.built.insert(index, built);
            self.order.push_back(index);
            while self.order.len() > KEEP {
                if let Some(old) = self.order.pop_front() {
                    self.built.remove(&old);
                }
            }
        }
        self.built.get(&index).ok_or_else(|| fail("That frame was let go."))
    }
}
