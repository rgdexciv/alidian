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
