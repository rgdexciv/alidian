use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Octree};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// A small patch of ground whose corner is at `x`.
fn patch(x: f64) -> Octree {
    let pos = (0..500).map(|i| [x + f64::from(i % 25) * 0.4, f64::from(i / 25) * 0.4, 0.0]).collect();
    octree::build(&mut MemSource::new(pos), &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

/// A recording of `frames` frames, two metres apart when positions are known.
fn record(s: &mut Session, frames: usize, poses: bool) {
    let times = (0..frames).map(|i| i as f64 * 0.1).collect();
    let positions = if poses { (0..frames).map(|i| [i as f64 * 2.0, 0.0, 0.0]).collect() } else { Vec::new() };
    s.recording_open("drive", "KITTI drive", times, positions, poses);
}

/// Answer every frame the session asks for, as the importer would.
fn serve(s: &mut Session) -> Vec<u32> {
    let wanted = s.frames_wanted();
    for &i in &wanted {
        s.frame_ready(i as usize, patch(f64::from(i) * 2.0));
    }
    wanted
}

fn frames(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("frames")).unwrap()
}

fn shown(s: &Session) -> Vec<u64> {
    frames(s)["shown"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect()
}

#[test]
fn sequence_without_poses_refuses_accumulate() {
    let mut s = Session::new();
    record(&mut s, 5, false);
    let refused = s.run("frame.accumulate", &json!({ "count": 3 })).unwrap_err();
    assert!(refused.contains("no positions"), "{refused}");
    assert!(s.run("frame.accumulate", &json!({ "count": 1 })).is_ok(), "one at a time is fine");
    assert_eq!(frames(&s)["layers"], 1);
}

#[test]
fn frames_are_asked_for_once_and_shown_one_at_a_time() {
    let mut s = Session::new();
    assert!(s.run("frame.next", &Value::Null).is_err(), "no recording is open");
    record(&mut s, 5, true);
    assert_eq!(s.frames_wanted(), [0]);
    assert!(s.frames_wanted().is_empty(), "asked for once");
    s.frame_ready(0, patch(0.0));
    assert_eq!(shown(&s), [0]);
    assert_eq!(s.scenes().count(), 1);

    s.run("frame.next", &Value::Null).unwrap();
    assert_eq!(frames(&s)["current"], 1);
    assert_eq!(s.scenes().count(), 1, "the old frame stays until the new one is here, so the view never goes empty");
    assert_eq!(serve(&mut s), [1]);
    assert_eq!(shown(&s), [1]);
    assert_eq!(s.scenes().count(), 1, "frame 1 took frame 0's place");

    s.run("frame.goto", &json!({ "frame": 5 })).unwrap();
    assert_eq!(frames(&s)["current"], 4);
    serve(&mut s);
    let _ = s.run("frame.next", &Value::Null);
    assert_eq!(frames(&s)["current"], 4, "there is no frame after the last");
    s.run("frame.prev", &Value::Null).unwrap();
    assert_eq!(frames(&s)["current"], 3);
    assert!(s.run("frame.goto", &json!({ "frame": "first" })).is_err());
}

#[test]
fn frames_with_positions_lay_over_one_another_and_the_view_follows() {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    record(&mut s, 10, true);
    serve(&mut s);
    s.run("frame.goto", &json!({ "frame": 6 })).unwrap();
    s.run("frame.accumulate", &json!({ "count": 4 })).unwrap();
    let mut wanted = serve(&mut s);
    wanted.sort_unstable();
    assert_eq!(wanted, [2, 3, 4, 5]);
    assert_eq!(shown(&s), [2, 3, 4, 5]);
    assert_eq!(s.scenes().count(), 4, "frame 0 was let go");

    let target = s.camera.target;
    s.run("frame.next", &Value::Null).unwrap();
    serve(&mut s);
    assert_eq!(shown(&s), [3, 4, 5, 6]);
    assert!((s.camera.target.x - target.x - 2.0).abs() < 1e-4, "the view moved on with the sensor");
    s.run("frame.follow", &Value::Null).unwrap();
    let target = s.camera.target;
    s.run("frame.next", &Value::Null).unwrap();
    assert_eq!(s.camera.target, target, "not when following is off");
    s.run("frame.accumulate", &json!({ "count": 500 })).unwrap();
    assert_eq!(frames(&s)["layers"], 10, "no more layers than frames");
}

#[test]
fn playing_steps_through_frames_that_are_ready_and_reads_ahead() {
    let mut s = Session::new();
    record(&mut s, 3, true);
    serve(&mut s);
    s.run("frame.fps", &json!({ "fps": 10 })).unwrap();
    s.run("frame.play", &Value::Null).unwrap();
    assert_eq!(frames(&s)["playing"], true);
    assert_eq!(s.frames_wanted(), [1], "the next frame is read ahead");
    s.advance(150.0);
    assert_eq!(frames(&s)["current"], 0, "it waits for the next frame to arrive");
    s.frame_ready(1, patch(2.0));
    s.advance(150.0);
    assert_eq!(frames(&s)["current"], 1);
    serve(&mut s);
    s.advance(150.0);
    assert_eq!(frames(&s)["current"], 2);
    serve(&mut s);
    s.advance(150.0);
    assert_eq!(frames(&s)["current"], 0, "it goes round again");
    s.run("frame.play", &Value::Null).unwrap();
    assert_eq!(frames(&s)["playing"], false);
}

#[test]
fn a_frame_that_cannot_be_read_stops_playing_and_says_so() {
    let mut s = Session::new();
    record(&mut s, 3, true);
    serve(&mut s);
    s.run("frame.play", &Value::Null).unwrap();
    let wanted = s.frames_wanted();
    s.frame_failed(wanted[0] as usize);
    assert_eq!(frames(&s)["playing"], false);
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("Frame 2"), "{status}");
}

#[test]
fn a_frame_that_fails_waits_before_it_is_asked_for_again() {
    let mut s = Session::new();
    record(&mut s, 3, true);
    let wanted = s.frames_wanted();
    s.frame_failed(wanted[0] as usize);
    assert!(s.frames_wanted().is_empty(), "not straight away");
    s.advance(400.0);
    assert!(s.frames_wanted().is_empty());
    s.advance(1_500.0);
    assert_eq!(s.frames_wanted(), wanted, "then once more");
}
