//! Registration: one cloud moved onto another by iterative closest points,
//! point to plane, and the move applied by building the cloud again.

use alidian_core::analysis::register::rebuild_moved;
use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use glam::{DMat4, DQuat, DVec3};
use serde_json::{json, Value};

fn rnd(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

/// A room corner with a ramp and boxes, sampled at random: a floor, two
/// walls, a ramp and three boxes' tops and sides, so every direction is held.
fn scene(seed: u64, n: usize) -> Vec<DVec3> {
    let mut s = seed;
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let (u, v) = (rnd(&mut s), rnd(&mut s));
        let p = match out.len() % 7 {
            0 => DVec3::new(u * 30.0, v * 30.0, 0.0),
            1 => DVec3::new(0.0, u * 30.0, v * 6.0),
            2 => DVec3::new(u * 30.0, 0.0, v * 6.0),
            3 => DVec3::new(10.0 + u * 8.0, 10.0 + v * 6.0, (u * 8.0) * 0.25),
            4 => DVec3::new(20.0 + u * 3.0, 4.0 + v * 2.0, 1.5),
            5 => DVec3::new(20.0, 4.0 + u * 2.0, v * 1.5),
            _ => DVec3::new(5.0 + u * 2.0, 20.0, v * 3.0),
        };
        out.push(p);
    }
    out
}

fn the_move() -> DMat4 {
    let turn = DQuat::from_euler(glam::EulerRot::ZYX, 3f64.to_radians(), 0.5f64.to_radians(), -0.4f64.to_radians());
    DMat4::from_rotation_translation(turn, DVec3::new(0.8, -0.5, 0.2))
}

fn build(points: &[DVec3]) -> Built {
    octree::build(&mut MemSource::new(points.iter().map(|p| p.to_array()).collect()), &BuildOpts::default(), &mut |_| {}).unwrap()
}

/// Sample a cloud as its worker would for the other side of a registration.
fn sample(built: &Built, voxel: f64) -> Vec<[f64; 3]> {
    let outcome = run(&Job::Sample { voxel, most: 200_000 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    outcome.points
}

#[test]
fn a_known_shift_and_turn_is_recovered() {
    let fixed = build(&scene(1, 24_000));
    // The same place scanned again from elsewhere: other points, moved away.
    let away = the_move().inverse();
    let moving = build(&scene(2, 24_000).iter().map(|p| away.transform_point3(*p)).collect::<Vec<_>>());
    let job = Job::Register { fixed: sample(&fixed, 0.25), voxel: 0.25 };
    let outcome = run(&job, &MemoryCloud::new(&moving.tree, &moving.chunks), &mut |_| {}).unwrap();
    let found = DMat4::from_cols_array(&outcome.transform.expect("a move is found"));
    let (_, turn, shift) = found.to_scale_rotation_translation();
    let (_, want_turn, want_shift) = the_move().to_scale_rotation_translation();
    assert!((shift - want_shift).length() < 0.01, "shift {shift} against {want_shift}");
    assert!(turn.angle_between(want_turn).to_degrees() < 0.05, "turned {}° off", turn.angle_between(want_turn).to_degrees());
    assert!(outcome.message.contains("RMS"), "{}", outcome.message);
}

#[test]
fn clouds_that_do_not_overlap_are_refused() {
    let fixed = build(&scene(1, 8000));
    let far = build(&scene(2, 8000).iter().map(|p| *p + DVec3::new(500.0, 0.0, 0.0)).collect::<Vec<_>>());
    let job = Job::Register { fixed: sample(&fixed, 0.5), voxel: 0.5 };
    let no = run(&job, &MemoryCloud::new(&far.tree, &far.chunks), &mut |_| {}).unwrap_err();
    assert!(no.contains("overlap"), "{no}");
}

#[test]
fn a_sample_keeps_one_point_a_voxel() {
    let built = build(&(0..10_000).map(|i| DVec3::new(f64::from(i % 100) * 0.1, f64::from(i / 100) * 0.1, 0.0)).collect::<Vec<_>>());
    let points = sample(&built, 1.0);
    assert_eq!(points.len(), 100, "a 10 by 10 m sheet in 1 m voxels");
}

#[test]
fn moving_a_cloud_keeps_each_points_place_in_its_source() {
    let points = scene(3, 5000);
    let built = build(&points);
    let total = built.tree.total;
    let moved = rebuild_moved(built, the_move().to_cols_array(), &mut |_| {}).unwrap();
    assert_eq!(moved.tree.total, total);
    for chunk in &moved.chunks {
        for (p, i) in chunk.pos.iter().zip(&chunk.index) {
            let world = DVec3::new(moved.tree.origin[0] + f64::from(p[0]), moved.tree.origin[1] + f64::from(p[1]), moved.tree.origin[2] + f64::from(p[2]));
            let want = the_move().transform_point3(points[*i as usize]);
            assert!((world - want).length() < 1e-3, "point {i}: {world} against {want}");
        }
    }
}

#[test]
fn registering_goes_through_both_clouds_and_is_applied_on_request() {
    let (a, b) = (build(&scene(1, 3000)), build(&scene(2, 3000)));
    let mut s = Session::new();
    let fixed = s.scene_open("fixed.las", a.tree.clone());
    let moving = s.scene_open("moving.las", b.tree.clone());
    assert!(s.run("analysis.register", &json!({ "moving": moving, "fixed": moving })).unwrap_err().contains("two"));
    s.run("analysis.register", &json!({ "moving": moving, "fixed": fixed })).unwrap();
    let first = s.take_analyses();
    assert_eq!((first.len(), first[0].1), (1, fixed), "the fixed cloud is sampled first");
    assert!(matches!(serde_json::from_str::<Job>(&first[0].2).unwrap(), Job::Sample { .. }));
    let sampled = Outcome { points: vec![[1.0, 2.0, 3.0]; 10], ..Outcome::default() };
    s.analysis_done(first[0].0, &serde_json::to_string(&sampled).unwrap()).unwrap();
    let second = s.take_analyses();
    assert_eq!(second[0].1, moving, "then the moving cloud is registered");
    let Job::Register { fixed: points, .. } = serde_json::from_str::<Job>(&second[0].2).unwrap() else {
        panic!("a registration");
    };
    assert_eq!(points.len(), 10);
    let found = Outcome { message: "Registered.".into(), transform: Some(the_move().to_cols_array()), ..Outcome::default() };
    s.analysis_done(second[0].0, &serde_json::to_string(&found).unwrap()).unwrap();
    let results: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let id = results["results"].as_array().unwrap().last().unwrap()["id"].clone();
    s.run("analysis.apply", &json!({ "result": id })).unwrap();
    let third = s.take_analyses();
    assert_eq!(third[0].1, moving);
    assert!(matches!(serde_json::from_str::<Job>(&third[0].2).unwrap(), Job::Move { .. }));
}

#[test]
fn one_plane_alone_holds_no_move() {
    // A car park: one plane, scanned with 2 mm of noise.
    let mut seed = 9;
    let floor: Vec<DVec3> = (0..6400).map(|i| DVec3::new(f64::from(i % 80) * 0.25, f64::from(i / 80) * 0.25, (rnd(&mut seed) - 0.5) * 0.004)).collect();
    let fixed = build(&floor);
    let moving = build(&floor.iter().map(|p| *p + DVec3::new(0.3, 0.2, 0.1)).collect::<Vec<_>>());
    let job = Job::Register { fixed: sample(&fixed, 0.25), voxel: 0.25 };
    let no = run(&job, &MemoryCloud::new(&moving.tree, &moving.chunks), &mut |_| {}).unwrap_err();
    assert!(no.contains("every direction"), "{no}");
}

#[test]
fn a_cloud_runs_one_analysis_at_a_time_and_a_move_is_applied_once() {
    let mut s = Session::new();
    let a = s.scene_open("a.las", build(&scene(1, 800)).tree);
    let b = s.scene_open("b.las", build(&scene(2, 800)).tree);
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "summary" } })).unwrap();
    let busy = s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "denoise" } })).unwrap_err();
    assert!(busy.contains("busy"), "{busy}");
    assert!(s.run("analysis.register", &json!({ "moving": a, "fixed": b })).unwrap_err().contains("busy"));
    // A move is not run by hand: only a result's is applied.
    assert!(s.run("analysis.run", &json!({ "scene": b, "job": { "kind": "move", "transform": the_move().to_cols_array() } })).is_err());
    let job = s.take_analyses()[0].0;
    s.analysis_done(job, &serde_json::to_string(&Outcome { message: "Counted.".into(), ..Outcome::default() }).unwrap()).unwrap();
    // A registration's result, applied: the cloud's index is replaced, and the move is not applied twice.
    s.run("analysis.register", &json!({ "moving": a, "fixed": b })).unwrap();
    let sample_job = s.take_analyses()[0].0;
    s.analysis_done(sample_job, &serde_json::to_string(&Outcome { points: vec![[0.0, 0.0, 0.0]; 20], ..Outcome::default() }).unwrap()).unwrap();
    let fit = s.take_analyses()[0].0;
    s.analysis_done(fit, &serde_json::to_string(&Outcome { message: "Fitted.".into(), transform: Some(the_move().to_cols_array()), ..Outcome::default() }).unwrap()).unwrap();
    let results: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let last = results["results"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["message"], "a.las onto b.las: Fitted.");
    assert!(last["job"]["fixed"].as_array().unwrap().is_empty(), "the result keeps the job without the other cloud's points");
    s.run("analysis.apply", &json!({ "result": last["id"] })).unwrap();
    let mv = s.take_analyses()[0].0;
    let moved = rebuild_moved(build(&scene(1, 800)), the_move().to_cols_array(), &mut |_| {}).unwrap();
    s.analysis_done_with(mv, &serde_json::to_string(&Outcome { message: "Moved.".into(), ..Outcome::default() }).unwrap(), Some(moved.tree.clone())).unwrap();
    assert_eq!(s.scene(a).unwrap().tree.origin, moved.tree.origin, "the moved index took the cloud's place");
    let results: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert!(results["results"].as_array().unwrap().last().unwrap()["message"].as_str().unwrap().contains("stay where they were"));
    assert!(s.run("analysis.apply", &json!({ "result": last["id"] })).unwrap_err().contains("already"));
}
