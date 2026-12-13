//! One box followed through the frames of a recording.

use datum_core::annotate::track::{BoxPose, Track};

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

use datum_core::annotate::track::follow;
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
