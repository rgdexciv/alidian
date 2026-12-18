//! KITTI recordings as sequences: raw drives (a folder per drive, with GPS
//! and inertial readings per frame), tracking sequences (numbered folders,
//! one readings file per sequence) and object frames (single sweeps, no
//! positions).

use crate::io::IoError;
use crate::sequence::{folders, join, Camera, Folder, Frame, ImageRef, Kind, Layout, Sequence};
use glam::{DMat3, DMat4, DVec3, DVec4};
use std::collections::{HashMap, HashSet};

/// Lines of `key: numbers`, or `key numbers`, as calibration files have them.
/// Lines without numbers are left out.
pub fn table(text: &str) -> HashMap<String, Vec<f64>> {
    text.lines()
        .filter_map(|line| {
            let (key, rest) = line.trim().split_once(|c: char| c == ':' || c.is_whitespace())?;
            let numbers: Vec<f64> = rest.split_whitespace().filter_map(|w| w.trim_start_matches(':').parse().ok()).collect();
            (!numbers.is_empty()).then(|| (key.trim().to_string(), numbers))
        })
        .collect()
}

fn numbers(bytes: &[u8]) -> Vec<f64> {
    String::from_utf8_lossy(bytes).split_whitespace().filter_map(|w| w.parse().ok()).collect()
}

/// A 3×3 matrix written row by row, as a turn.
fn rows33(v: &[f64]) -> Option<DMat4> {
    (v.len() >= 9).then(|| DMat4::from_cols(DVec4::new(v[0], v[3], v[6], 0.0), DVec4::new(v[1], v[4], v[7], 0.0), DVec4::new(v[2], v[5], v[8], 0.0), DVec4::W))
}

/// A 3×4 matrix written row by row, as a turn and a shift.
fn rows34(v: &[f64]) -> Option<DMat4> {
    (v.len() >= 12).then(|| DMat4::from_cols(DVec4::new(v[0], v[4], v[8], 0.0), DVec4::new(v[1], v[5], v[9], 0.0), DVec4::new(v[2], v[6], v[10], 0.0), DVec4::new(v[3], v[7], v[11], 1.0)))
}

/// A turn written as nine numbers and a shift as three.
fn turn_shift(r: &[f64], t: &[f64]) -> Option<DMat4> {
    let mut m = rows33(r)?;
    m.w_axis = DVec4::new(*t.first()?, *t.get(1)?, *t.get(2)?, 1.0);
    Some(m)
}

fn first_of<'a>(t: &'a HashMap<String, Vec<f64>>, keys: &[&str]) -> Option<&'a Vec<f64>> {
    keys.iter().find_map(|k| t.get(*k))
}

/// A camera from its projection matrix `p` (3×4, row by row), the turn that
/// rectifies it and the lidar-to-camera transform.
pub fn camera(name: &str, p: &[f64], rect: DMat4, velo_to_cam: DMat4) -> Option<Camera> {
    if p.len() < 12 {
        return None;
    }
    let (fx, skew, cx, fy, cy) = (p[0], p[1], p[2], p[5], p[6]);
    if fx.abs() < 1e-9 || fy.abs() < 1e-9 {
        return None;
    }
    // P = K [I | b]: the last column is K b.
    let bz = p[11];
    let by = (p[7] - cy * bz) / fy;
    let bx = (p[3] - skew * by - cx * bz) / fx;
    let shift = DMat4::from_translation(DVec3::new(bx, by, bz));
    Some(Camera { name: name.to_string(), intrinsic: [[fx, skew, cx], [0.0, fy, cy], [0.0, 0.0, 1.0]], from_lidar: shift * rect * velo_to_cam, to_reference: rect * velo_to_cam })
}

/// Where the inertial unit was, from one line of GPS and inertial readings
/// (latitude, longitude, altitude, roll, pitch, yaw, ...), on a Mercator
/// map scaled at the first frame's latitude.
fn oxts_pose(v: &[f64], scale: f64) -> Option<DMat4> {
    const EARTH: f64 = 6_378_137.0;
    let [lat, lon, alt, roll, pitch, yaw] = <[f64; 6]>::try_from(v.get(..6)?).ok()?;
    let x = scale * lon.to_radians() * EARTH;
    let y = scale * EARTH * ((90.0 + lat).to_radians() / 2.0).tan().ln();
    let turn = DMat3::from_rotation_z(yaw) * DMat3::from_rotation_y(pitch) * DMat3::from_rotation_x(roll);
    let mut m = DMat4::from_mat3(turn);
    m.w_axis = DVec4::new(x, y, alt, 1.0);
    m.is_finite().then_some(m)
}

/// Each frame's lidar pose relative to the first frame's, from the readings
/// of each frame. `None` for every frame when any frame lacks readings.
fn lidar_poses(readings: &[Option<Vec<f64>>], imu_to_velo: Option<DMat4>) -> Vec<Option<DMat4>> {
    let none = vec![None; readings.len()];
    let Some(lat0) = readings.first().and_then(|r| r.as_ref()).and_then(|v| v.first().copied()) else {
        return none;
    };
    let scale = lat0.to_radians().cos();
    let velo_to_imu = imu_to_velo.map_or(DMat4::IDENTITY, |m| m.inverse());
    let whole: Option<Vec<DMat4>> = readings.iter().map(|r| r.as_ref().and_then(|v| oxts_pose(v, scale)).map(|imu| imu * velo_to_imu)).collect();
    let Some(whole) = whole else {
        return none;
    };
    let back = whole[0].inverse();
    whole.into_iter().map(|p| Some(back * p)).collect()
}

/// Seconds of the day from a line like "2011-09-26 13:02:25.964389445".
fn clock(line: &str) -> Option<f64> {
    let time = line.trim().rsplit(' ').next()?;
    let mut parts = time.split(':');
    let (h, m, s): (f64, f64, f64) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some(h * 3600.0 + m * 60.0 + s)
}

fn bins(folder: &dyn Folder, dir: &str) -> Vec<String> {
    folder.list(dir).into_iter().filter(|n| n.ends_with(".bin")).collect()
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(s, _)| s)
}

fn calib_text(folder: &dyn Folder, path: &str) -> Option<HashMap<String, Vec<f64>>> {
    folder.read(path).ok().map(|b| table(&String::from_utf8_lossy(&b)))
}

/// Look for a KITTI recording in the folder.
pub fn open(folder: &dyn Folder) -> Result<Option<Sequence>, IoError> {
    for dir in folders(folder, 4) {
        let entries = folder.list(&dir);
        if entries.iter().any(|e| e == "velodyne_points/") {
            return open_raw(folder, &dir).map(Some);
        }
        if entries.iter().any(|e| e == "velodyne/") {
            let inside = folder.list(&join(&dir, "velodyne"));
            if inside.iter().any(|e| e.ends_with('/')) {
                return open_tracking(folder, &dir).map(Some);
            }
            if inside.iter().any(|e| e.ends_with(".bin")) {
                return open_object(folder, &dir).map(Some);
            }
        }
    }
    Ok(None)
}

/// A raw drive: `drive` holds `velodyne_points/data/*.bin`, `oxts/data/*.txt`
/// and `image_02/data/*.png`; the calibration files sit beside it or in it.
pub fn open_raw(folder: &dyn Folder, drive: &str) -> Result<Sequence, IoError> {
    let sweeps = join(drive, "velodyne_points/data");
    let names = bins(folder, &sweeps);
    if names.is_empty() {
        return Err(IoError::Format("This KITTI drive has no lidar sweeps in velodyne_points/data.".into()));
    }
    let parent = drive.rsplit_once('/').map_or("", |(p, _)| p);
    let calib = |name: &str| [drive, parent, ""].iter().find_map(|d| calib_text(folder, &join(d, name)));
    let velo_to_cam = calib("calib_velo_to_cam.txt").and_then(|t| turn_shift(t.get("R")?, t.get("T")?));
    let imu_to_velo = calib("calib_imu_to_velo.txt").and_then(|t| turn_shift(t.get("R")?, t.get("T")?));
    let mut cameras: Vec<(Camera, String)> = Vec::new();
    if let (Some(velo_to_cam), Some(cam)) = (velo_to_cam, calib("calib_cam_to_cam.txt")) {
        let rect = cam.get("R_rect_00").and_then(|r| rows33(r)).unwrap_or(DMat4::IDENTITY);
        for (n, key) in [(2, "P_rect_02"), (3, "P_rect_03")] {
            if let Some(found) = cam.get(key).and_then(|p| camera(&format!("Camera {n}"), p, rect, velo_to_cam)) {
                cameras.push((found, join(drive, &format!("image_0{n}/data"))));
            }
        }
    }
    let times: Vec<f64> = folder.read(&join(drive, "velodyne_points/timestamps.txt")).map(|b| String::from_utf8_lossy(&b).lines().filter_map(clock).collect()).unwrap_or_default();
    let readings: Vec<Option<Vec<f64>>> = names.iter().map(|n| folder.read(&join(drive, &format!("oxts/data/{}.txt", stem(n)))).ok().map(|b| numbers(&b))).collect();
    let poses = lidar_poses(&readings, imu_to_velo);
    let name = drive.rsplit('/').next().unwrap_or(drive).to_string();
    Ok(assemble(Kind::KittiRaw, name, folder, &sweeps, &names, &times, poses, cameras, "png"))
}

/// A tracking set: `base` holds `velodyne/<seq>/*.bin`, `oxts/<seq>.txt`,
/// `calib/<seq>.txt` and `image_02/<seq>/*.png`. The first sequence is
/// opened.
pub fn open_tracking(folder: &dyn Folder, base: &str) -> Result<Sequence, IoError> {
    let seq = folder.list(&join(base, "velodyne")).into_iter().find(|e| e.ends_with('/')).map(|e| e.trim_end_matches('/').to_string()).ok_or_else(|| IoError::Format("This KITTI tracking folder has no sequences.".into()))?;
    let sweeps = join(base, &format!("velodyne/{seq}"));
    let names = bins(folder, &sweeps);
    if names.is_empty() {
        return Err(IoError::Format(format!("KITTI tracking sequence {seq} has no lidar sweeps.")));
    }
    let calib = calib_text(folder, &join(base, &format!("calib/{seq}.txt")));
    let mut cameras = Vec::new();
    if let Some(t) = &calib {
        let rect = first_of(t, &["R_rect", "R0_rect"]).and_then(|r| rows33(r)).unwrap_or(DMat4::IDENTITY);
        if let (Some(p), Some(v2c)) = (t.get("P2"), first_of(t, &["Tr_velo_cam", "Tr_velo_to_cam"]).and_then(|m| rows34(m))) {
            if let Some(found) = camera("Camera 2", p, rect, v2c) {
                cameras.push((found, join(base, &format!("image_02/{seq}"))));
            }
        }
    }
    let imu_to_velo = calib.as_ref().and_then(|t| first_of(t, &["Tr_imu_velo", "Tr_imu_to_velo"]).and_then(|m| rows34(m)));
    let lines: Vec<Vec<f64>> = folder.read(&join(base, &format!("oxts/{seq}.txt"))).map(|b| String::from_utf8_lossy(&b).lines().map(|l| numbers(l.as_bytes())).collect()).unwrap_or_default();
    let readings: Vec<Option<Vec<f64>>> = names.iter().map(|n| stem(n).parse::<usize>().ok().and_then(|k| lines.get(k)).filter(|v| v.len() >= 6).cloned()).collect();
    let poses = lidar_poses(&readings, imu_to_velo);
    let times: Vec<f64> = names.iter().enumerate().map(|(i, n)| stem(n).parse::<f64>().unwrap_or(i as f64) * 0.1).collect();
    Ok(assemble(Kind::KittiTracking, format!("Sequence {seq}"), folder, &sweeps, &names, &times, poses, cameras, "png"))
}

/// Object frames: `base` holds `velodyne/*.bin`, `calib/*.txt` and
/// `image_2/*.png`, each frame on its own, with no positions.
pub fn open_object(folder: &dyn Folder, base: &str) -> Result<Sequence, IoError> {
    let sweeps = join(base, "velodyne");
    let names = bins(folder, &sweeps);
    let mut cameras = Vec::new();
    if let Some(t) = names.first().and_then(|n| calib_text(folder, &join(base, &format!("calib/{}.txt", stem(n))))) {
        let rect = first_of(&t, &["R0_rect", "R_rect"]).and_then(|r| rows33(r)).unwrap_or(DMat4::IDENTITY);
        if let (Some(p), Some(v2c)) = (t.get("P2"), first_of(&t, &["Tr_velo_to_cam", "Tr_velo_cam"]).and_then(|m| rows34(m))) {
            if let Some(found) = camera("Camera 2", p, rect, v2c) {
                cameras.push((found, join(base, "image_2")));
            }
        }
    }
    let times: Vec<f64> = (0..names.len()).map(|i| i as f64).collect();
    let name = base.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or("KITTI objects").to_string();
    Ok(assemble(Kind::KittiObject, name, folder, &sweeps, &names, &times, vec![None; names.len()], cameras, "png"))
}

/// Frames from sweep names, times and poses, with the pictures each camera
/// has for them.
#[allow(clippy::too_many_arguments)]
fn assemble(kind: Kind, name: String, folder: &dyn Folder, sweeps: &str, names: &[String], times: &[f64], poses: Vec<Option<DMat4>>, cameras: Vec<(Camera, String)>, picture: &str) -> Sequence {
    let pictures: Vec<HashSet<String>> = cameras.iter().map(|(_, dir)| folder.list(dir).into_iter().collect()).collect();
    let start = times.first().copied().unwrap_or(0.0);
    let has_poses = !poses.is_empty() && poses.iter().all(Option::is_some);
    let frames = names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let file = format!("{}.{picture}", stem(n));
            let images = cameras.iter().zip(&pictures).enumerate().filter(|(_, (_, have))| have.contains(&file)).map(|(k, ((_, dir), _))| ImageRef { camera: k, path: join(dir, &file) }).collect();
            Frame { time: times.get(i).map_or(i as f64 * 0.1, |t| t - start), pose: if has_poses { poses[i] } else { None }, points: join(sweeps, n), layout: Layout::KittiBin, images, token: None }
        })
        .collect();
    Sequence { kind, name, frames, cameras: cameras.into_iter().map(|(c, _)| c).collect(), has_poses, global: None }
}
