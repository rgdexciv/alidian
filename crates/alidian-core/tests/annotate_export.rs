//! Labels written in other tools' formats.

use alidian_core::annotate::export::{kitti_box, kitti_object_line, kitti_tracking_line};
use alidian_core::annotate::track::BoxPose;
use alidian_core::io::kitti;
use glam::{DMat3, DMat4, DVec3, DVec4};

const P2: [f64; 12] = [7.215377e+02, 0.0, 6.095593e+02, 4.485728e+01, 0.0, 7.215377e+02, 1.728540e+02, 2.163791e-01, 0.0, 0.0, 1.0, 2.745884e-03];
const RECT: [f64; 9] = [9.999239e-01, 9.837760e-03, -7.445048e-03, -9.869795e-03, 9.999421e-01, -4.278459e-03, 7.402527e-03, 4.351614e-03, 9.999631e-01];
const VELO_R: [f64; 9] = [7.533745e-03, -9.999714e-01, -6.166020e-04, 1.480249e-02, 7.280733e-04, -9.998902e-01, 9.998621e-01, 7.523790e-03, 1.480755e-02];
const VELO_T: [f64; 3] = [-4.069766e-03, -7.631618e-02, -2.717806e-01];
const IMAGE: [f64; 2] = [1242.0, 375.0];

fn rows(r: [f64; 9], t: [f64; 3]) -> DMat4 {
    let mut m = DMat4::from_mat3(DMat3::from_cols_array(&r).transpose());
    m.w_axis = DVec4::new(t[0], t[1], t[2], 1.0);
    m
}

/// Rectified camera 0 coordinates, as KITTI's label files use.
fn reference(p: DVec3) -> DVec3 {
    (rows(RECT, [0.0; 3]) * rows(VELO_R, VELO_T)).transform_point3(p)
}

/// The pixel in camera 2's photo by the book: P2 · R_rect · Tr_velo_to_cam · x.
fn pixel(p: DVec3) -> [f64; 2] {
    let x = reference(p).extend(1.0);
    let row = |i: usize| P2[i * 4] * x.x + P2[i * 4 + 1] * x.y + P2[i * 4 + 2] * x.z + P2[i * 4 + 3] * x.w;
    [row(0) / row(2), row(1) / row(2)]
}

fn wrap(a: f64) -> f64 {
    (a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI
}

#[test]
fn kitti_object_lines_match_the_official_layout() {
    let cam = kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap();
    // A car 12 m ahead and 1.5 m to the left, on the road 1.73 m below the lidar, turned 20 degrees.
    let pose = BoxPose { center: [12.0, 1.5, -0.98], size: [4.0, 1.8, 1.5], yaw: 20f64.to_radians() };
    let b = kitti_box("Car", &pose, &cam, IMAGE, 1).expect("in the photo");

    let bottom = reference(DVec3::new(12.0, 1.5, -0.98 - 0.75));
    let ry = wrap(-pose.yaw - std::f64::consts::FRAC_PI_2);
    let alpha = wrap(ry - bottom.x.atan2(bottom.z));
    let (s, c) = pose.yaw.sin_cos();
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for (u, v, w) in [(1.0, 1.0, 1.0), (1.0, -1.0, 1.0), (-1.0, 1.0, 1.0), (-1.0, -1.0, 1.0), (1.0, 1.0, -1.0), (1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (-1.0, -1.0, -1.0)] {
        let (du, dv) = (u * 2.0, v * 0.9);
        let px = pixel(DVec3::new(12.0 + du * c - dv * s, 1.5 + du * s + dv * c, -0.98 + w * 0.75));
        for k in 0..2 {
            lo[k] = lo[k].min(px[k]);
            hi[k] = hi[k].max(px[k]);
        }
    }
    let bbox = [lo[0].max(0.0), lo[1].max(0.0), hi[0].min(IMAGE[0]), hi[1].min(IMAGE[1])];

    let line = kitti_object_line(&b);
    let tokens: Vec<&str> = line.split(' ').collect();
    assert_eq!(tokens.len(), 15, "{line}");
    assert_eq!((tokens[0], tokens[1], tokens[2]), ("Car", "0.00", "1"));
    let want = [alpha, bbox[0], bbox[1], bbox[2], bbox[3], 1.5, 1.8, 4.0, bottom.x, bottom.y, bottom.z, ry];
    for (token, w) in tokens[3..].iter().zip(want) {
        assert_eq!(*token, format!("{w:.2}"), "{line}");
    }
}

#[test]
fn a_box_cut_by_the_photo_edge_is_truncated_and_one_behind_is_left_out() {
    let cam = kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap();
    // Far to the left: partly out of the picture.
    let edge = kitti_box("Car", &BoxPose { center: [8.0, 7.0, -0.98], size: [4.0, 1.8, 1.5], yaw: 0.0 }, &cam, IMAGE, 0).expect("partly in the photo");
    assert!(edge.truncated > 0.05 && edge.truncated < 1.0, "{}", edge.truncated);
    assert_eq!(edge.bbox[0], 0.0);
    // Behind the car: not in the photo at all.
    assert!(kitti_box("Car", &BoxPose { center: [-10.0, 0.0, -0.98], size: [4.0, 1.8, 1.5], yaw: 0.0 }, &cam, IMAGE, 0).is_none());
}

#[test]
fn kitti_tracking_lines_carry_frame_and_track_id() {
    let cam = kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap();
    let b = kitti_box("Pedestrian", &BoxPose { center: [9.0, -1.0, -0.85], size: [0.8, 0.6, 1.75], yaw: 0.0 }, &cam, IMAGE, 0).unwrap();
    let line = kitti_tracking_line(14, 3, &b);
    let tokens: Vec<&str> = line.split(' ').collect();
    assert_eq!(tokens.len(), 17, "{line}");
    assert_eq!((tokens[0], tokens[1], tokens[2], tokens[3], tokens[4]), ("14", "3", "Pedestrian", "0", "0"));
}

// --- exports from the session ------------------------------------------------------

use alidian_core::export::{self as points_export, Job};
use alidian_core::io::{self, Format, MemSource, OpenOpts};
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

fn camera2() -> alidian_core::sequence::Camera {
    kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap()
}

/// A KITTI-like recording of two frames with positions (the sensor still),
/// ground ahead of it, and camera 2's calibration.
fn kitti_drive(kind: &str) -> Session {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s.recording_open("drive", kind, vec![0.0, 0.1], vec![[0.0; 3]; 2], true);
    s.recording_cameras(vec![camera2()], vec![Some(DMat4::IDENTITY); 2], vec![Vec::new(); 2]);
    let ground: Vec<[f64; 3]> = (0..40).flat_map(|i| (0..40).map(move |j| [4.0 + f64::from(i) * 0.5, -10.0 + f64::from(j) * 0.5, -1.73])).collect();
    let built = octree::build(&mut MemSource::new(ground), &BuildOpts::default(), &mut |_| {}).unwrap();
    for _ in 0..10 {
        s.update(W / H, H);
        for i in s.frames_wanted() {
            s.frame_ready(i as usize, built.tree.clone());
        }
        for (scene, node) in s.node_wanted() {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    s
}

fn add_car(s: &mut Session, x: f64) {
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    s.run("draw.cuboid", &Value::Null).unwrap();
    s.place_box([x, 1.5, -0.98], [4.0, 1.8, 1.5], 0.0).unwrap();
}

#[test]
fn a_template_renames_and_skips_classes() {
    let mut s = kitti_drive("KITTI drive");
    add_car(&mut s, 12.0);
    let text = s.kitti_labels(false).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].starts_with("Car 0.00 0 "), "{text}");
    // The template renames, then skips.
    s.run("label.template", &json!({ "class": "car", "name": "Van" })).unwrap();
    assert!(s.kitti_labels(false).unwrap().starts_with("Van "));
    s.run("label.template", &json!({ "class": "car", "skip": true })).unwrap();
    assert_eq!(s.kitti_labels(false).unwrap(), "");
}

#[test]
fn kitti_tracking_labels_cover_every_frame_of_a_track() {
    let mut s = kitti_drive("KITTI drive");
    add_car(&mut s, 12.0);
    let id = serde_json::from_str::<Value>(&s.snapshot("draw")).unwrap()["objects"][0]["id"].clone();
    s.run("frame.goto", &json!({ "frame": 2 })).unwrap();
    s.run("draw.update", &json!({ "id": id, "cx": 13.0 })).unwrap();
    let text = s.kitti_labels(true).unwrap();
    let frames: Vec<&str> = text.lines().map(|l| l.split(' ').next().unwrap()).collect();
    assert_eq!(frames, ["0", "1"], "{text}");
    assert!(text.lines().all(|l| l.split(' ').nth(1) == Some("0")), "one track, id 0");
}

#[test]
fn nuscenes_export_is_only_for_nuscenes_scenes() {
    let mut s = kitti_drive("KITTI drive");
    add_car(&mut s, 12.0);
    assert!(s.nuscenes_tables().unwrap_err().contains("nuScenes"));

    let mut n = kitti_drive("nuScenes scene");
    n.recording_source(vec![Some("a1".into()), Some("a2".into())], Some(DMat4::from_translation(DVec3::new(400.0, 1100.0, 0.0))));
    add_car(&mut n, 12.0);
    let tables = n.nuscenes_tables().unwrap();
    let names: Vec<&str> = tables.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["sample_annotation.json", "instance.json", "category.json", "attribute.json"]);
    let annotations: Value = serde_json::from_str(&tables[0].1).unwrap();
    let rows = annotations.as_array().unwrap();
    assert_eq!(rows.len(), 1, "the box has one key frame: one annotation");
    assert_eq!(rows[0]["sample_token"], "a1");
    assert!((rows[0]["translation"][0].as_f64().unwrap() - 412.0).abs() < 1e-9, "in the global frame");
    assert_eq!(rows[0]["token"].as_str().unwrap().len(), 32);
    let categories: Value = serde_json::from_str(&tables[2].1).unwrap();
    assert_eq!(categories[0]["name"], "vehicle.car");
}

#[test]
fn las_export_writes_painted_classes() {
    let pts: Vec<[f64; 3]> = (0..100).map(|i| [f64::from(i % 10), f64::from(i / 10), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(pts), &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut painted = vec![0u8; 100];
    painted[7] = 2;
    painted[42] = 6;
    let job = Job { chunks: &built.chunks, origin: built.tree.origin, attrs: built.tree.attrs, clips: &[], crs: &[], painted: Some(&painted) };
    let bytes = points_export::export(&job, Format::Las, &mut |_| {}).unwrap();
    let mut src = io::open(Box::new(std::io::Cursor::new(bytes)), Format::Las, &OpenOpts::default()).unwrap();
    let mut out = alidian_core::cloud::Points::default();
    while src.read([0.0; 3], 1000, &mut out).unwrap() > 0 {}
    let class_at = |x: f64, y: f64| out.pos.iter().position(|p| (f64::from(p[0]) - x).abs() < 1e-3 && (f64::from(p[1]) - y).abs() < 1e-3).map(|i| out.class[i]);
    assert_eq!((class_at(7.0, 0.0), class_at(2.0, 4.0), class_at(3.0, 3.0)), (Some(2), Some(6), Some(0)));
}

#[test]
fn class_files_have_one_entry_per_point() {
    let mut s = kitti_drive("KITTI drive");
    let scene = s.frame_scene(0).unwrap();
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    s.run("seg.brush", &Value::Null).unwrap();
    let total = s.scene(scene).unwrap().tree.total as usize;
    let before = s.class_file().unwrap();
    assert_eq!(before.len(), total);
    assert!(before.iter().all(|c| *c == 0));
}
