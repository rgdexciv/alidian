//! A drive or a scene recorded frame by frame: one lidar sweep a frame, where
//! the sensor was at the time when that is known, and the pictures taken
//! with it. Sweeps are read when they are wanted, not all at once.

use crate::cloud::Points;
use crate::io::IoError;
use glam::{DMat4, DVec3};
use std::collections::BTreeMap;

/// The files of a folder the owner dropped or chose, by path from its top
/// with `/` between parts.
pub trait Folder {
    fn read(&self, path: &str) -> Result<Vec<u8>, IoError>;
    /// What lies directly in `dir` (`""` for the top), sorted; folders end
    /// in `/`.
    fn list(&self, dir: &str) -> Vec<String>;
}

/// A folder held in memory.
#[derive(Default)]
pub struct MemFolder {
    files: BTreeMap<String, Vec<u8>>,
}

impl MemFolder {
    pub fn new() -> MemFolder {
        MemFolder::default()
    }

    pub fn with(mut self, path: &str, bytes: impl Into<Vec<u8>>) -> MemFolder {
        self.files.insert(path.trim_start_matches('/').to_string(), bytes.into());
        self
    }
}

impl Folder for MemFolder {
    fn read(&self, path: &str) -> Result<Vec<u8>, IoError> {
        self.files.get(path).cloned().ok_or_else(|| IoError::Format(format!("The folder has no file \"{path}\".")))
    }

    fn list(&self, dir: &str) -> Vec<String> {
        list_paths(self.files.keys().map(String::as_str), dir)
    }
}

/// What lies directly in `dir`, from a list of every file's path.
pub fn list_paths<'a>(paths: impl Iterator<Item = &'a str>, dir: &str) -> Vec<String> {
    let prefix = if dir.is_empty() { String::new() } else { format!("{}/", dir.trim_end_matches('/')) };
    let mut out: Vec<String> = paths
        .filter_map(|p| p.strip_prefix(&prefix))
        .map(|rest| match rest.split_once('/') {
            Some((first, _)) => format!("{first}/"),
            None => rest.to_string(),
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `dir` and `name` joined with `/`.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.trim_end_matches('/').to_string()
    } else {
        format!("{}/{}", dir.trim_end_matches('/'), name.trim_end_matches('/'))
    }
}

/// A camera, and how the lidar's frame maps into its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    pub name: String,
    /// Pixel = intrinsic · (x/z, y/z, 1) in the camera's frame: x right, y
    /// down, z ahead.
    pub intrinsic: [[f64; 3]; 3],
    /// From the lidar's frame to the camera's.
    pub from_lidar: DMat4,
    /// From the lidar's frame to the camera frame label files are written
    /// in: for KITTI the rectified camera 0, for other sources this camera.
    pub to_reference: DMat4,
}

impl Camera {
    /// Where a point given in the lidar's frame shows in this camera's
    /// picture, in pixels; `None` when it is behind the camera.
    pub fn project(&self, p: DVec3) -> Option<[f64; 2]> {
        let c = self.from_lidar.transform_point3(p);
        if c.z <= 1e-6 {
            return None;
        }
        let k = &self.intrinsic;
        let (x, y) = (c.x / c.z, c.y / c.z);
        Some([k[0][0] * x + k[0][1] * y + k[0][2], k[1][1] * y + k[1][2]])
    }
}

/// A picture taken with a frame.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageRef {
    /// Index into `Sequence::cameras`.
    pub camera: usize,
    pub path: String,
}

/// How a sweep's points are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Four little-endian floats a point: x, y, z, reflectance from 0 to 1.
    KittiBin,
    /// Five little-endian floats a point: x, y, z, intensity from 0 to 255,
    /// ring.
    NuScenesBin,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    /// Seconds from the first frame.
    pub time: f64,
    /// From the lidar's frame at this moment to the first frame's lidar
    /// frame, when known.
    pub pose: Option<DMat4>,
    /// Where the sweep is in the folder.
    pub points: String,
    pub layout: Layout,
    pub images: Vec<ImageRef>,
    /// The source's own name for the moment (nuScenes' sample token), when it has one.
    pub token: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    KittiRaw,
    KittiTracking,
    KittiObject,
    NuScenes,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::KittiRaw => "KITTI drive",
            Kind::KittiTracking => "KITTI tracking sequence",
            Kind::KittiObject => "KITTI object frames",
            Kind::NuScenes => "nuScenes scene",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sequence {
    pub kind: Kind,
    pub name: String,
    pub frames: Vec<Frame>,
    pub cameras: Vec<Camera>,
    /// Whether every frame knows where it was, so frames can be laid over
    /// one another.
    pub has_poses: bool,
    /// Where the first frame's sensor was on the source's map (nuScenes'
    /// global frame), when known.
    pub global: Option<DMat4>,
}

impl Sequence {
    /// The sweep of frame `i`, in the first frame's lidar frame when `world`
    /// and the frame's pose is known, else in its own.
    pub fn points(&self, folder: &dyn Folder, i: usize, world: bool) -> Result<Points, IoError> {
        let frame = self.frames.get(i).ok_or_else(|| IoError::Format(format!("There is no frame {}.", i + 1)))?;
        let bytes = folder.read(&frame.points)?;
        let (stride, scale) = match frame.layout {
            Layout::KittiBin => (16, 65535.0),
            Layout::NuScenesBin => (20, 257.0),
        };
        let pose = if world { frame.pose } else { None };
        let mut out = Points::default();
        for (n, record) in bytes.chunks_exact(stride).enumerate() {
            let f = |k: usize| f32::from_le_bytes([record[4 * k], record[4 * k + 1], record[4 * k + 2], record[4 * k + 3]]);
            let (x, y, z, i) = (f(0), f(1), f(2), f(3));
            if !(x.is_finite() && y.is_finite() && z.is_finite()) {
                continue;
            }
            let p = DVec3::new(f64::from(x), f64::from(y), f64::from(z));
            let p = pose.map_or(p, |m| m.transform_point3(p));
            out.pos.push([p.x as f32, p.y as f32, p.z as f32]);
            out.intensity.push(if i.is_finite() { (f64::from(i) * scale).clamp(0.0, 65535.0) as u16 } else { 0 });
            out.index.push(n as u32);
        }
        Ok(out)
    }
}

/// Find what the folder holds and open it: a KITTI drive, tracking sequence
/// or object set, or a nuScenes scene.
pub fn open(folder: &dyn Folder) -> Result<Sequence, IoError> {
    if let Some(found) = crate::io::kitti::open(folder)? {
        return Ok(found);
    }
    if let Some(found) = crate::io::nuscenes::open(folder)? {
        return Ok(found);
    }
    Err(IoError::Unsupported("This folder holds no KITTI drive, tracking sequence or object set, and no nuScenes tables.".into()))
}

/// Every folder under `dir`, nearest first, down to `depth` levels.
pub(crate) fn folders(folder: &dyn Folder, depth: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut at = 0;
    while at < out.len() {
        let dir = out[at].clone();
        at += 1;
        if dir.matches('/').count() + usize::from(!dir.is_empty()) > depth {
            continue;
        }
        for entry in folder.list(&dir) {
            if entry.ends_with('/') {
                out.push(join(&dir, &entry));
            }
        }
    }
    out
}
