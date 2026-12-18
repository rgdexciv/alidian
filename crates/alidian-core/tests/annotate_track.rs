//! One box followed through the frames of a recording.

use alidian_core::annotate::track::{BoxPose, Track};

fn pose(x: f64, yaw_deg: f64, length: f64) -> BoxPose {
    BoxPose { center: [x, 0.0, 1.0], size: [length, 2.0, 1.5], yaw: yaw_deg.to_radians() }
}

/// The smaller angle between two headings, in degrees.
fn apart(a: f64, b: f64) -> f64 {
    let d = (a - b).to_degrees().rem_euclid(360.0);
    d.min(360.0 - d)
}

#[test]
fn between_keys_the_box_moves_and_turns_the_short_way() {
    let mut t = Track::default();
    t.keys.insert(10, pose(10.0, -179.0, 5.0));
    t.keys.insert(0, pose(0.0, 179.0, 4.0));
    let half = t.at(5).expect("between its keys");
    assert!((half.center[0] - 5.0).abs() < 1e-12);
    assert!((half.size[0] - 4.5).abs() < 1e-12);
    // 179 to -179 degrees is two degrees through 180, not 358 the long way.
    assert!(apart(half.yaw, 180f64.to_radians()) < 1e-9, "{}", half.yaw.to_degrees());
    assert_eq!(t.at(0), Some(pose(0.0, 179.0, 4.0)));
    assert_eq!(t.at(10), Some(pose(10.0, -179.0, 5.0)));
}

#[test]
fn outside_its_keys_a_track_is_not_shown() {
    let mut t = Track::default();
    assert_eq!(t.at(0), None);
    t.keys.insert(4, pose(1.0, 0.0, 4.0));
    assert_eq!(t.at(4), Some(pose(1.0, 0.0, 4.0)));
    assert_eq!((t.at(3), t.at(5)), (None, None));
    t.keys.insert(8, pose(5.0, 90.0, 4.0));
    assert_eq!((t.at(3), t.at(9)), (None, None));
    assert_eq!(t.span(), Some((4, 8)));
}

#[test]
fn a_track_round_trips_through_its_file_form() {
    let mut t = Track::default();
    t.keys.insert(2, pose(1.5, 30.0, 4.2));
    t.keys.insert(12, pose(9.25, 45.0, 4.2));
    let text = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<Track>(&text).unwrap(), t);
}

use alidian_core::annotate::track::follow;
use glam::{DVec2, DVec3};

/// A frame: flat ground at z = 0, and a 4 x 2 x 1.5 m car of points with its middle at `at`.
fn frame(at: Option<[f64; 2]>) -> Vec<DVec3> {
    let mut out = Vec::new();
    for i in -40..40 {
        for j in -20..20 {
            out.push(DVec3::new(f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0));
        }
    }
    if let Some([x, y]) = at {
        for a in 0..=20 {
            for b in 0..=10 {
                for h in 1..=7 {
                    let (u, v, z) = (f64::from(a) * 0.2 - 2.0, f64::from(b) * 0.2 - 1.0, f64::from(h) * 0.2);
                    if a == 0 || a == 20 || b == 0 || b == 10 || h == 7 {
                        out.push(DVec3::new(x + u, y + v, z));
                    }
                }
            }
        }
    }
    out
}

fn flat(_: DVec2) -> Option<f64> {
    Some(0.0)
}

#[test]
fn following_a_moving_cluster_keeps_its_box_on_it() {
    // The car drives 1 m a frame along x, drifting 0.1 m a frame sideways.
    let truth = |f: usize| [-12.0 + f as f64, 0.1 * f as f64];
    let mut pose = BoxPose { center: [truth(0)[0], truth(0)[1], 0.75], size: [4.0, 2.0, 1.5], yaw: 0.0 };
    let mut velocity = DVec3::ZERO;
    for f in 1..=12 {
        let (next, moved) = follow(pose, velocity, &frame(Some(truth(f))), &flat).expect("the car is still there");
        let off = (DVec2::from([next.center[0], next.center[1]]) - DVec2::from(truth(f))).length();
        assert!(off < 0.3, "frame {f}: {off} m off");
        assert_eq!(next.size, pose.size, "the size is kept");
        assert!(next.yaw.abs() < 0.2, "frame {f}: heading {}", next.yaw.to_degrees());
        (pose, velocity) = (next, moved);
    }
    assert!((velocity.x - 1.0).abs() < 0.3);
}

#[test]
fn following_stops_where_the_points_end() {
    let pose = BoxPose { center: [0.0, 0.0, 0.75], size: [4.0, 2.0, 1.5], yaw: 0.0 };
    assert!(follow(pose, DVec3::new(1.0, 0.0, 0.0), &frame(None), &flat).is_none());
    assert!(follow(pose, DVec3::ZERO, &[], &flat).is_none());
}

// --- tracks in the session ----------------------------------------------------------

use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Octree};
use alidian_core::session::Session;
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

/// Frame `f`'s points in the world: flat ground, and a car of points
/// driving 1 m a frame along x from x = 4, for frames before `gone`.
fn world(f: usize, gone: usize) -> Octree {
    let car = (f < gone).then_some([4.0 + f as f64, 0.0]);
    let pts: Vec<[f64; 3]> = frame(car).iter().map(|p| [p.x, p.y, p.z]).collect();
    octree::build(&mut MemSource::new(pts), &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

/// A recording of `n` frames with positions (the sensor still), the car gone from frame `gone` on.
fn drive(n: usize, gone: usize, poses: bool) -> Session {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    let positions = if poses { vec![[0.0; 3]; n] } else { Vec::new() };
    s.recording_open("drive", "KITTI raw", (0..n).map(|i| i as f64 * 0.1).collect(), positions, poses);
    serve(&mut s, gone);
    s.run("view.fit", &Value::Null).unwrap();
    s.update(W / H, H);
    s
}

/// Answer every frame and part the session asks for.
fn serve(s: &mut Session, gone: usize) {
    for _ in 0..30 {
        s.update(W / H, H);
        let frames = s.frames_wanted();
        for &i in &frames {
            s.frame_ready(i as usize, world(i as usize, gone));
        }
        let nodes = s.node_wanted();
        for &(scene, node) in &nodes {
            let f = (0..64).find(|f| s.frame_scene(*f) == Some(scene)).unwrap_or(0);
            let car = (f < gone).then_some([4.0 + f as f64, 0.0]);
            let pts: Vec<[f64; 3]> = frame(car).iter().map(|p| [p.x, p.y, p.z]).collect();
            let built = octree::build(&mut MemSource::new(pts), &BuildOpts::default(), &mut |_| {}).unwrap();
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
        s.advance(16.0);
        if frames.is_empty() && nodes.is_empty() && !s.following() {
            break;
        }
    }
}

fn the_car(s: &Session) -> Value {
    let all: Value = serde_json::from_str(&s.snapshot("draw")).unwrap();
    all["objects"][0].clone()
}

fn keys(s: &Session) -> Vec<usize> {
    the_car(s)["track"]["keys"].as_object().map(|k| k.keys().map(|f| f.parse().unwrap()).collect()).unwrap_or_default()
}

fn key_x(s: &Session, f: usize) -> f64 {
    the_car(s)["track"]["keys"][f.to_string()]["center"][0].as_f64().unwrap()
}

/// A car box placed on frame 0 round the car, through the drawing file.
fn place_car(s: &mut Session) {
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    s.run("draw.cuboid", &Value::Null).unwrap();
    s.place_box([4.0, 0.0, 0.75], [4.0, 2.0, 1.5], 0.0).unwrap();
}

fn go(s: &mut Session, frame: usize) {
    s.run("frame.goto", &json!({ "frame": frame + 1 })).unwrap();
    serve(s, 99);
}

#[test]
fn a_box_in_a_recording_with_poses_becomes_a_track() {
    let mut s = drive(4, 99, true);
    place_car(&mut s);
    assert_eq!(keys(&s), [0]);
    assert!(the_car(&s)["frame"].is_null(), "a track belongs to no single frame");
}

#[test]
fn editing_on_another_frame_adds_a_key() {
    let mut s = drive(6, 99, true);
    place_car(&mut s);
    let id = the_car(&s)["id"].clone();
    go(&mut s, 4);
    s.run("draw.update", &json!({ "id": id, "cx": 8.0, "cy": 0.0 })).unwrap();
    assert_eq!(keys(&s), [0, 4]);
    assert_eq!(serde_json::from_str::<Value>(&s.snapshot("draw")).unwrap()["steps"].as_array().unwrap().last().unwrap()["name"], "Key frame");
    // Frame 2 shows the box between: half way.
    go(&mut s, 2);
    let photo_free: Value = serde_json::from_str(&s.snapshot("draw")).unwrap();
    assert_eq!(photo_free["objects"][0]["now"]["center"][0], 6.0);
    // A key can be taken away again, but not the last one.
    go(&mut s, 4);
    s.run("draw.select", &json!({ "id": id })).unwrap();
    s.run("track.key_delete", &Value::Null).unwrap();
    assert_eq!(keys(&s), [0]);
    go(&mut s, 0);
    assert!(s.run("track.key_delete", &Value::Null).is_err());
}

#[test]
fn following_a_moving_cluster_keeps_its_box_on_it_in_the_session() {
    let mut s = drive(6, 99, true);
    place_car(&mut s);
    s.run("track.follow", &json!({ "frames": 5 })).unwrap();
    serve(&mut s, 99);
    assert_eq!(keys(&s), [0, 1, 2, 3, 4, 5]);
    for f in 1..=5 {
        assert!((key_x(&s, f) - (4.0 + f as f64)).abs() < 0.3, "frame {f}: {}", key_x(&s, f));
    }
    let steps: Value = serde_json::from_str(&s.snapshot("draw")).unwrap();
    assert_eq!(steps["steps"].as_array().unwrap().last().unwrap()["name"], "Follow");
}

#[test]
fn following_stops_where_the_points_end_in_the_session() {
    let mut s = drive(8, 4, true);
    place_car(&mut s);
    s.run("track.follow", &json!({ "frames": 7 })).unwrap();
    serve(&mut s, 4);
    assert_eq!(keys(&s), [0, 1, 2, 3]);
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("frame 5"), "{}", status["message"]);
}

#[test]
fn a_track_needs_poses() {
    let mut s = drive(4, 99, false);
    place_car(&mut s);
    assert!(the_car(&s)["track"].is_null());
    assert_eq!(the_car(&s)["frame"], 0);
    let refused = s.run("track.follow", &json!({ "frames": 3 })).unwrap_err();
    assert!(refused.contains("positions"), "{refused}");
}

#[test]
fn the_frames_panel_lists_the_key_frames_of_the_selected_box() {
    let mut s = drive(6, 99, true);
    place_car(&mut s);
    let panel = serde_json::to_value(s.panels()).unwrap();
    let frames = panel.as_array().unwrap().iter().find(|p| p["id"] == "frames").unwrap().to_string();
    assert!(frames.contains("Key frames of Car 1"), "{frames}");
    assert!(frames.contains("\"track.follow\""));
    assert!(frames.contains("\"frame.goto\""));
}
