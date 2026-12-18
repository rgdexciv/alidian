//! nuScenes: one scene's key frames, found through the tables (scene,
//! sample, sample_data, ego_pose, calibrated_sensor, sensor) that link
//! every sweep and picture by token.

use crate::io::IoError;
use crate::sequence::{folders, join, Camera, Folder, Frame, ImageRef, Kind, Layout, Sequence};
use glam::{DMat4, DQuat, DVec3};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct SceneRow {
    name: String,
    first_sample_token: String,
}

#[derive(Deserialize)]
struct SampleRow {
    token: String,
    timestamp: i64,
    next: String,
}

#[derive(Deserialize)]
struct DataRow {
    sample_token: String,
    ego_pose_token: String,
    calibrated_sensor_token: String,
    filename: String,
    is_key_frame: bool,
}

#[derive(Deserialize)]
struct PoseRow {
    token: String,
    translation: [f64; 3],
    /// w, x, y, z.
    rotation: [f64; 4],
}

#[derive(Deserialize)]
struct CalibRow {
    token: String,
    sensor_token: String,
    translation: [f64; 3],
    rotation: [f64; 4],
    #[serde(default)]
    camera_intrinsic: Vec<Vec<f64>>,
}

#[derive(Deserialize)]
struct SensorRow {
    token: String,
    channel: String,
    modality: String,
}

fn place(translation: [f64; 3], rotation: [f64; 4]) -> DMat4 {
    let [w, x, y, z] = rotation;
    let turn = DQuat::from_xyzw(x, y, z, w);
    let turn = if turn.length_squared() > 0.0 { turn.normalize() } else { DQuat::IDENTITY };
    DMat4::from_rotation_translation(turn, DVec3::from(translation))
}

/// Look for nuScenes tables in the folder and open the first scene.
pub fn open(folder: &dyn Folder) -> Result<Option<Sequence>, IoError> {
    let Some(tables) = folders(folder, 3).into_iter().find(|d| {
        let here = folder.list(d);
        here.iter().any(|e| e == "scene.json") && here.iter().any(|e| e == "sample_data.json")
    }) else {
        return Ok(None);
    };
    // File names in the tables start from the folder above the tables.
    let root = tables.rsplit_once('/').map_or("", |(p, _)| p).to_string();
    fn read<T: DeserializeOwned>(folder: &dyn Folder, tables: &str, name: &str) -> Result<Vec<T>, IoError> {
        serde_json::from_slice(&folder.read(&join(tables, name))?).map_err(|e| IoError::Format(format!("The nuScenes table {name} could not be read: {e}.")))
    }
    let mut scenes: Vec<SceneRow> = read(folder, &tables, "scene.json")?;
    let samples: Vec<SampleRow> = read(folder, &tables, "sample.json")?;
    let data: Vec<DataRow> = read(folder, &tables, "sample_data.json")?;
    let poses: Vec<PoseRow> = read(folder, &tables, "ego_pose.json")?;
    let calibs: Vec<CalibRow> = read(folder, &tables, "calibrated_sensor.json")?;
    let sensors: Vec<SensorRow> = read(folder, &tables, "sensor.json")?;

    scenes.sort_by(|a, b| a.name.cmp(&b.name));
    let count = scenes.len();
    let scene = scenes.into_iter().next().ok_or_else(|| IoError::Format("The nuScenes tables hold no scene.".into()))?;
    let sample_by: HashMap<&str, &SampleRow> = samples.iter().map(|s| (s.token.as_str(), s)).collect();
    let pose_by: HashMap<&str, &PoseRow> = poses.iter().map(|p| (p.token.as_str(), p)).collect();
    let calib_by: HashMap<&str, &CalibRow> = calibs.iter().map(|c| (c.token.as_str(), c)).collect();
    let sensor_by: HashMap<&str, &SensorRow> = sensors.iter().map(|s| (s.token.as_str(), s)).collect();
    let mut rows_by: HashMap<&str, Vec<&DataRow>> = HashMap::new();
    for row in data.iter().filter(|r| r.is_key_frame) {
        rows_by.entry(row.sample_token.as_str()).or_default().push(row);
    }
    let sensor_of = |row: &DataRow| -> Option<(&SensorRow, &CalibRow)> {
        let calib = calib_by.get(row.calibrated_sensor_token.as_str())?;
        Some((*sensor_by.get(calib.sensor_token.as_str())?, *calib))
    };

    let mut frames = Vec::new();
    let mut cameras: Vec<Camera> = Vec::new();
    let mut first: Option<(DMat4, i64)> = None;
    let mut token = scene.first_sample_token.as_str();
    let mut steps = 0usize;
    while let Some(sample) = sample_by.get(token) {
        steps += 1;
        if steps > samples.len() {
            break; // the samples loop back on themselves
        }
        token = sample.next.as_str();
        let rows = rows_by.get(sample.token.as_str()).map_or(&[][..], Vec::as_slice);
        let Some((lidar, lidar_sensor)) = rows.iter().find_map(|r| sensor_of(r).filter(|(s, _)| s.channel == "LIDAR_TOP").map(|(_, c)| (*r, c))) else {
            continue;
        };
        let to_ego = place(lidar_sensor.translation, lidar_sensor.rotation);
        let pose = pose_by.get(lidar.ego_pose_token.as_str()).map(|p| place(p.translation, p.rotation) * to_ego);
        let mut images = Vec::new();
        for row in rows {
            let Some((sensor, calib)) = sensor_of(row).filter(|(s, _)| s.modality == "camera") else {
                continue;
            };
            let k = match cameras.iter().position(|c| c.name == sensor.channel) {
                Some(k) => k,
                None => {
                    let m = &calib.camera_intrinsic;
                    let at = |r: usize, c: usize| m.get(r).and_then(|row| row.get(c)).copied().unwrap_or(0.0);
                    let intrinsic = [[at(0, 0), at(0, 1), at(0, 2)], [at(1, 0), at(1, 1), at(1, 2)], [0.0, 0.0, 1.0]];
                    // Both sensors are placed on the vehicle; the small move of the
                    // vehicle between the sweep and the picture is left out.
                    let from_lidar = place(calib.translation, calib.rotation).inverse() * to_ego;
                    cameras.push(Camera { name: sensor.channel.clone(), intrinsic, from_lidar, to_reference: from_lidar });
                    cameras.len() - 1
                }
            };
            images.push(ImageRef { camera: k, path: join(&root, &row.filename) });
        }
        let (base, start) = *first.get_or_insert((pose.unwrap_or(DMat4::IDENTITY), sample.timestamp));
        frames.push(Frame { time: (sample.timestamp - start) as f64 / 1e6, pose: pose.map(|p| base.inverse() * p), points: join(&root, &lidar.filename), layout: Layout::NuScenesBin, images, token: Some(sample.token.clone()) });
    }
    if frames.is_empty() {
        return Err(IoError::Format(format!("The nuScenes scene {} has no lidar sweeps.", scene.name)));
    }
    let has_poses = frames.iter().all(|f| f.pose.is_some());
    if !has_poses {
        for frame in &mut frames {
            frame.pose = None;
        }
    }
    let name = if count > 1 { format!("{} (1 of {count} scenes)", scene.name) } else { scene.name };
    let global = first.map(|(base, _)| base).filter(|_| has_poses);
    Ok(Some(Sequence { kind: Kind::NuScenes, name, frames, cameras, has_poses, global }))
}
