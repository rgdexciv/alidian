//! Cloud places in a camera's photo, and photo pixels back into the cloud.

use alidian_core::annotate::camera::{clip_to_photo, ray_of_pixel, to_pixel, NEAR};
use alidian_core::io::kitti;
use alidian_core::sequence::Camera;
use glam::{DMat3, DMat4, DVec2, DVec3, DVec4};

// KITTI raw 2011_09_26, camera 2: projection, rectification and lidar to camera.
const P2: [f64; 12] = [7.215377e+02, 0.0, 6.095593e+02, 4.485728e+01, 0.0, 7.215377e+02, 1.728540e+02, 2.163791e-01, 0.0, 0.0, 1.0, 2.745884e-03];
const RECT: [f64; 9] = [9.999239e-01, 9.837760e-03, -7.445048e-03, -9.869795e-03, 9.999421e-01, -4.278459e-03, 7.402527e-03, 4.351614e-03, 9.999631e-01];
const VELO_R: [f64; 9] = [7.533745e-03, -9.999714e-01, -6.166020e-04, 1.480249e-02, 7.280733e-04, -9.998902e-01, 9.998621e-01, 7.523790e-03, 1.480755e-02];
const VELO_T: [f64; 3] = [-4.069766e-03, -7.631618e-02, -2.717806e-01];

/// A 4×4 from a row-by-row 3×3 turn and a shift.
fn rows(r: [f64; 9], t: [f64; 3]) -> DMat4 {
    let mut m = DMat4::from_mat3(DMat3::from_cols_array(&r).transpose());
    m.w_axis = DVec4::new(t[0], t[1], t[2], 1.0);
    m
}

fn camera() -> Camera {
    kitti::camera("Camera 2", &P2, rows(RECT, [0.0; 3]), rows(VELO_R, VELO_T)).unwrap()
}

/// The pixel by the book: P2 · R_rect · Tr_velo_to_cam · x.
fn by_the_book(p: DVec3) -> DVec2 {
    let x = rows(RECT, [0.0; 3]) * rows(VELO_R, VELO_T) * p.extend(1.0);
    let row = |i: usize| P2[i * 4] * x.x + P2[i * 4 + 1] * x.y + P2[i * 4 + 2] * x.z + P2[i * 4 + 3] * x.w;
    DVec2::new(row(0) / row(2), row(1) / row(2))
}

#[test]
fn a_point_ahead_projects_to_its_pixel() {
    let cam = camera();
    for p in [DVec3::new(10.0, 0.0, 0.0), DVec3::new(25.0, 4.0, -1.5), DVec3::new(6.0, -2.0, 0.5)] {
        let px = to_pixel(&cam, DMat4::IDENTITY, p).expect("ahead of the camera");
        assert!((px - by_the_book(p)).length() < 1e-6, "{px} vs {}", by_the_book(p));
    }
    // The frame's sensor 5 m along the world's x: a world place 15 m along is 10 m ahead of it.
    let from_world = DMat4::from_translation(DVec3::new(-5.0, 0.0, 0.0));
    let px = to_pixel(&cam, from_world, DVec3::new(15.0, 0.0, 0.0)).unwrap();
    assert!((px - by_the_book(DVec3::new(10.0, 0.0, 0.0))).length() < 1e-6);
}

#[test]
fn points_behind_the_camera_project_to_nothing() {
    let cam = camera();
    assert_eq!(to_pixel(&cam, DMat4::IDENTITY, DVec3::new(-10.0, 0.0, 0.0)), None);
    // A hand's width in front of the lidar is still behind the camera's near plane.
    assert_eq!(to_pixel(&cam, DMat4::IDENTITY, DVec3::new(0.05, 0.0, 0.0)), None);
    assert_eq!(to_pixel(&cam, DMat4::IDENTITY, DVec3::new(f64::NAN, 0.0, 0.0)), None);
}

#[test]
fn a_line_crossing_the_near_plane_is_cut_not_wrapped() {
    let cam = camera();
    let pieces = clip_to_photo(&cam, DMat4::IDENTITY, &[DVec3::new(10.0, 1.0, 0.0), DVec3::new(-10.0, 1.0, 0.0)], false);
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].len(), 2);
    assert!((pieces[0][0] - by_the_book(DVec3::new(10.0, 1.0, 0.0))).length() < 1e-6);
    assert!(pieces[0].iter().all(|p| p.is_finite()));
    // A square around the camera, half behind it: what is ahead is kept, nothing wraps.
    let square = [DVec3::new(8.0, 4.0, 0.0), DVec3::new(-8.0, 4.0, 0.0), DVec3::new(-8.0, -4.0, 0.0), DVec3::new(8.0, -4.0, 0.0)];
    let cut = clip_to_photo(&cam, DMat4::IDENTITY, &square, true);
    assert!(!cut.is_empty() && cut.iter().flatten().all(|p| p.is_finite()));
    // Wholly behind: nothing.
    assert!(clip_to_photo(&cam, DMat4::IDENTITY, &[DVec3::new(-5.0, 1.0, 0.0), DVec3::new(-9.0, -1.0, 0.0)], false).is_empty());
    // Wholly ahead and closed: one loop back to its start.
    let ahead = clip_to_photo(&cam, DMat4::IDENTITY, &[DVec3::new(9.0, 1.0, 0.0), DVec3::new(9.0, -1.0, 0.0), DVec3::new(12.0, 0.0, 1.0)], true);
    assert_eq!((ahead.len(), ahead[0].len()), (1, 4));
    const { assert!(NEAR > 0.0) };
}

#[test]
fn a_pixel_ray_passes_through_the_place_that_made_it() {
    let cam = camera();
    let from_world = DMat4::from_translation(DVec3::new(-5.0, 2.0, -1.0));
    for p in [DVec3::new(15.0, 0.0, 0.0), DVec3::new(30.0, 6.0, -1.5), DVec3::new(9.0, -2.0, 1.0)] {
        let px = to_pixel(&cam, from_world, p).unwrap();
        let (o, d) = ray_of_pixel(&cam, from_world, px);
        assert!((d.length() - 1.0).abs() < 1e-12);
        let t = (p - o).dot(d);
        assert!(t > 0.0 && (o + d * t - p).length() < 1e-6, "{}", (o + d * t - p).length());
    }
}

// --- photos in the session --------------------------------------------------------

use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

/// A wall of points 10 m ahead of the sensor: y from -2 to 2, z from -1.5 to 0.5, every 20 cm.
fn wall() -> Vec<[f64; 3]> {
    (0..21).flat_map(|j| (0..11).map(move |k| [10.0, -2.0 + f64::from(j) * 0.2, -1.5 + f64::from(k) * 0.2])).collect()
}

/// A recording of two frames without positions, each the wall, with camera 2's photos.
fn recording(cameras: bool) -> Session {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s.recording_open("drive", "KITTI raw", vec![0.0, 0.1], Vec::new(), false);
    if cameras {
        let images = (0..2).map(|f| vec![(0, format!("drive/image_02/data/{f:010}.png"))]).collect();
        s.recording_cameras(vec![camera()], Vec::new(), images);
    }
    let built = octree::build(&mut MemSource::new(wall()), &BuildOpts::default(), &mut |_| {}).unwrap();
    for _ in 0..10 {
        s.update(W / H, H);
        for i in s.frames_wanted() {
            s.frame_ready(i as usize, built.tree.clone());
        }
        for (scene, node) in s.node_wanted() {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    s.update(W / H, H);
    s
}

fn photo(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("photo")).unwrap()
}

#[test]
fn a_pixel_ray_finds_the_cloud_point_it_passes() {
    let mut s = recording(true);
    let p = DVec3::new(10.0, 0.4, -0.3);
    let px = to_pixel(&camera(), DMat4::IDENTITY, p).unwrap();
    s.run("photo.click", &json!({ "u": px.x, "v": px.y })).unwrap();
    let marked = &photo(&s)["marked"];
    let got = DVec3::new(marked[0].as_f64().unwrap(), marked[1].as_f64().unwrap(), marked[2].as_f64().unwrap());
    assert!((got - p).length() < 1e-3, "{got}");
    // And the mark is shown in the photo where it was clicked.
    let mark = &photo(&s)["mark"];
    assert!((mark[0].as_f64().unwrap() - px.x).abs() < 0.5 && (mark[1].as_f64().unwrap() - px.y).abs() < 0.5);
    // Clicking the sky finds nothing, and says so.
    assert!(s.run("photo.click", &json!({ "u": 600.0, "v": 2.0 })).is_err());
}

#[test]
fn boxes_project_as_twelve_edges() {
    let mut s = recording(true);
    let objects = json!([{ "id": "c", "name": "Car 1", "frame": 0, "shape": { "kind": "cuboid", "center": [12.0, 0.0, -1.0], "size": [4.0, 1.8, 1.5], "yaw": 0.0 } }]);
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": objects }).to_string(), false).unwrap();
    let outlines = photo(&s)["outlines"].as_array().cloned().unwrap();
    assert_eq!(outlines.len(), 12);
    assert!(outlines.iter().all(|o| o["points"].as_array().unwrap().iter().flat_map(|p| p.as_array().unwrap()).all(|v| v.as_f64().is_some_and(f64::is_finite))));
    // On frame 1 the box (of frame 0) is not there.
    s.run("frame.next", &Value::Null).unwrap();
    s.update(W / H, H);
    assert!(photo(&s)["outlines"].as_array().unwrap().is_empty());
}

#[test]
fn the_photo_follows_the_frame() {
    let mut s = recording(true);
    assert_eq!(photo(&s)["path"], "drive/image_02/data/0000000000.png");
    s.run("frame.next", &Value::Null).unwrap();
    s.update(W / H, H);
    assert_eq!(photo(&s)["path"], "drive/image_02/data/0000000001.png");
}

#[test]
fn a_recording_without_calibration_says_so_in_the_photo_panel() {
    let s = recording(false);
    let panel = serde_json::to_value(s.panels()).unwrap();
    let photo = panel.as_array().unwrap().iter().find(|p| p["id"] == "photo").unwrap();
    let said = photo["widgets"].to_string();
    assert!(said.contains("no camera calibration"), "{said}");
}
