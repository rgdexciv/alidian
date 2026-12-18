//! What the Processing review found: moves applied twice, small offsets
//! refused, every change held at once, undo out of order, slots reused,
//! slow dense clouds, stray points, sparse clouds called noise, misleading
//! messages, lost precision, control-point files, and the wrong cloud coloured.

use alidian_core::analysis::colour::{colour_points, Ortho};
use alidian_core::analysis::register::rebuild_moved;
use alidian_core::analysis::{run, Chunk, Cloud, Job, MemoryCloud, Outcome};
use alidian_core::cloud::Points;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use glam::{DMat4, DVec3};
use serde_json::{json, Value};
use std::time::Instant;

fn rnd(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

/// The room of the registration tests: floor, walls, a ramp and boxes.
fn room(seed: u64, n: usize, at: DVec3) -> Vec<DVec3> {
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
        out.push(p + at);
    }
    out
}

fn build(points: &[DVec3]) -> Built {
    octree::build(&mut MemSource::new(points.iter().map(|p| p.to_array()).collect()), &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn build_classed(points: &[([f64; 3], u8)]) -> Built {
    let mut src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn sample(built: &Built, voxel: f64) -> Vec<[f64; 3]> {
    run(&Job::Sample { voxel, most: 200_000 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap().points
}

/// Register `moving` onto `fixed` and give the move found.
fn register(fixed: &Built, moving: &Built) -> Result<(DMat4, String), String> {
    let o = run(&Job::Register { fixed: sample(fixed, 0.25), voxel: 0.25 }, &MemoryCloud::new(&moving.tree, &moving.chunks), &mut |_| {})?;
    Ok((DMat4::from_cols_array(&o.transform.ok_or("no move")?), o.message))
}

fn results(s: &Session) -> Vec<Value> {
    let v: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    v["results"].as_array().cloned().unwrap_or_default()
}

/// A finished analysis on `scene` with this outcome.
fn finish(s: &mut Session, scene: u32, kind: &str, outcome: Value) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": kind } })).unwrap();
    let job = s.take_analyses()[0].0;
    s.analysis_done(job, &outcome.to_string()).unwrap();
}

fn small_tree() -> alidian_core::octree::Octree {
    build(&room(1, 800, DVec3::ZERO)).tree
}

#[test]
fn a_move_is_applied_once_and_older_moves_go_stale() {
    let mut s = Session::new();
    let a = s.scene_open("a.las", small_tree());
    let b = s.scene_open("b.las", small_tree());
    let t = DMat4::from_translation(DVec3::new(0.5, 0.0, 0.0)).to_cols_array();
    // Two registrations of a onto b, the second applied.
    for _ in 0..2 {
        s.run("analysis.register", &json!({ "moving": a, "fixed": b })).unwrap();
        let sampled = s.take_analyses()[0].0;
        s.analysis_done(sampled, &json!({ "points": [[0.0, 0.0, 0.0]] }).to_string()).unwrap();
        let fit = s.take_analyses()[0].0;
        s.analysis_done(fit, &json!({ "message": "Fitted.", "transform": t }).to_string()).unwrap();
    }
    s.run("analysis.apply", &json!({ "result": 2 })).unwrap();
    let mv = s.take_analyses()[0].0;
    let moved = rebuild_moved(build(&room(1, 800, DVec3::ZERO)), t, &mut |_| {}).unwrap();
    // The worker answers with the move it made.
    s.analysis_done_with(mv, &json!({ "message": "Moved 800 points.", "transform": t }).to_string(), Some(moved.tree)).unwrap();
    let list = results(&s);
    let last = list.last().unwrap();
    assert!(last["transform"].is_null(), "the move's own result has nothing to apply");
    assert!(s.run("analysis.apply", &json!({ "result": last["id"] })).is_err());
    assert_eq!(list[0]["stale"], true, "the older fit was for the cloud where it was");
    let no = s.run("analysis.apply", &json!({ "result": 1 })).unwrap_err();
    assert!(no.contains("moved since"), "{no}");
}

#[test]
fn after_a_georeference_is_applied_its_control_points_move_with_the_cloud() {
    let mut s = Session::new();
    let a = s.scene_open("a.las", small_tree());
    let t = DMat4::from_translation(DVec3::new(100.0, 200.0, 0.0));
    let text: String = [[1.0, 2.0, 0.0], [20.0, 3.0, 0.0], [5.0, 25.0, 0.0]]
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let q = t.transform_point3(DVec3::from_array(*p));
            format!("P{i},{},{},{},{},{},{}\n", p[0], p[1], p[2], q.x, q.y, q.z)
        })
        .collect();
    s.run("georef.paste", &json!({ "text": text })).unwrap();
    s.run("georef.solve", &json!({ "scene": a })).unwrap();
    s.run("analysis.apply", &json!({ "result": 1 })).unwrap();
    let mv = s.take_analyses()[0].0;
    let moved = rebuild_moved(build(&room(1, 800, DVec3::ZERO)), t.to_cols_array(), &mut |_| {}).unwrap();
    s.analysis_done_with(mv, &json!({ "message": "Moved." }).to_string(), Some(moved.tree)).unwrap();
    // Solved again, the control points need no further move.
    s.run("georef.solve", &json!({ "scene": a })).unwrap();
    let again = results(&s).last().unwrap().clone();
    let m = DMat4::from_cols_array(&serde_json::from_value::<[f64; 16]>(again["transform"].clone()).unwrap());
    assert!(m.abs_diff_eq(DMat4::IDENTITY, 1e-6), "{m}");
}

#[test]
fn single_axis_offsets_and_a_turn_are_registered() {
    let fixed = build(&room(1, 24_000, DVec3::ZERO));
    let turn = DMat4::from_rotation_z(0.5f64.to_radians());
    for (name, away) in [("east", DMat4::from_translation(DVec3::X * 0.3)), ("north", DMat4::from_translation(DVec3::Y * 0.3)), ("up", DMat4::from_translation(DVec3::Z * 0.3)), ("turn", turn)] {
        let moving = build(&room(2, 24_000, DVec3::ZERO).iter().map(|p| away.inverse().transform_point3(*p)).collect::<Vec<_>>());
        let (found, said) = register(&fixed, &moving).unwrap_or_else(|e| panic!("{name}: {e}"));
        for p in [DVec3::ZERO, DVec3::new(30.0, 30.0, 6.0)] {
            let miss = (found.transform_point3(p) - away.transform_point3(p)).length();
            assert!(miss < 0.01, "{name}: {miss} m off ({said})");
        }
    }
}

#[test]
fn a_turn_in_projected_coordinates_reports_how_far_the_cloud_moves() {
    let far = DVec3::new(512_000.0, 4_649_000.0, 100.0);
    let fixed = build(&room(1, 24_000, far));
    let middle = far + DVec3::new(15.0, 15.0, 2.0);
    let away = DMat4::from_translation(middle) * DMat4::from_rotation_z(0.5f64.to_radians()) * DMat4::from_translation(-middle);
    let moving = build(&room(2, 24_000, far).iter().map(|p| away.inverse().transform_point3(*p)).collect::<Vec<_>>());
    let (_, said) = register(&fixed, &moving).unwrap();
    let mut words = said.split("The move: ").nth(1).unwrap_or("").split(' ');
    let value: f64 = words.next().and_then(|v| v.parse().ok()).unwrap_or(f64::MAX);
    let metres = if words.next() == Some("mm") { value / 1000.0 } else { value };
    assert!(metres < 1.0, "{said}");
}

#[test]
fn class_changes_are_kept_by_part() {
    let mut points: Vec<([f64; 3], u8)> = (0..3600).map(|i| ([f64::from(i % 60) * 0.5, f64::from(i / 60) * 0.5, 0.0], 1)).collect();
    points.push(([15.0, 15.0, 40.0], 1));
    let built = build_classed(&points);
    let o = run(&Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    let parts: Vec<u32> = o.changes.parts().collect();
    let mut unique = parts.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(parts.len(), unique.len(), "one entry a part");
    assert_eq!(o.changes.len(), 1, "the one stray point");
    assert!(o.changes.bytes() <= 5 * o.changes.len() + 64 * parts.len(), "{} bytes", o.changes.bytes());
}

/// A cloud that says it is huge and holds nothing.
struct Huge;
impl Cloud for Huge {
    fn count(&self) -> u64 {
        61_000_000
    }
    fn each(&self, _each: &mut dyn FnMut(&Chunk) -> bool) {}
}

#[test]
fn a_cloud_too_large_to_change_at_once_is_refused() {
    for job in [Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }, Job::Classify { cell: 1.0, slope: 0.3, window: 33.0, tolerance: 0.3 }] {
        let no = run(&job, &Huge, &mut |_| {}).unwrap_err();
        assert!(no.contains("million"), "{no}");
    }
}

#[test]
fn only_the_newest_change_of_a_cloud_is_undone() {
    let mut s = Session::new();
    let a = s.scene_open("a.las", small_tree());
    finish(&mut s, a, "summary", json!({ "message": "Classified.", "undo": 1, "changed": [0] }));
    finish(&mut s, a, "summary", json!({ "message": "Denoised.", "undo": 2, "changed": [0] }));
    let no = s.run("analysis.undo", &json!({ "result": 1 })).unwrap_err();
    assert!(no.contains("newer"), "{no}");
    s.run("analysis.undo", &json!({ "result": 2 })).unwrap();
    let job = s.take_analyses()[0].0;
    s.analysis_done(job, &json!({ "message": "Put back." }).to_string()).unwrap();
    s.run("analysis.undo", &json!({ "result": 1 })).unwrap();
}

#[test]
fn closing_a_cloud_lets_go_of_its_changes_and_moves() {
    let mut s = Session::new();
    let a = s.scene_open("a.las", small_tree());
    finish(&mut s, a, "summary", json!({ "message": "Classified.", "undo": 1, "changed": [0] }));
    s.scene_close(a);
    let list = results(&s);
    assert!(list[0]["undo"].is_null(), "the worker that kept the change is gone");
    // Another cloud in the same place in the list does not take its result.
    let other = s.scene_open("other.las", small_tree());
    assert!(s.run("analysis.undo", &json!({ "result": 1 })).is_err());
    assert_ne!(results(&s)[0]["scene"], other);
}

#[test]
fn denoising_a_dense_patch_stays_quick() {
    let mut seed = 5;
    let points: Vec<[f64; 3]> = (0..40_000).map(|_| [rnd(&mut seed) * 10.0, rnd(&mut seed) * 10.0, rnd(&mut seed) * 0.02]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let t = Instant::now();
    run(&Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    // A debug build on a busy laptop: the quadratic search took minutes here.
    assert!(t.elapsed().as_secs_f64() < 60.0, "took {:.1} s", t.elapsed().as_secs_f64());
}

#[test]
fn a_stray_point_far_away_does_not_spoil_denoising() {
    let far = [512_000.0, 4_649_000.0, 100.0];
    let mut points: Vec<([f64; 3], u8)> = (0..6400).map(|i| ([far[0] + f64::from(i % 80) * 0.5, far[1] + f64::from(i / 80) * 0.5, far[2]], 1)).collect();
    points.push(([far[0] + 20.0, far[1] + 20.0, far[2] + 50.0], 1));
    points.push(([0.0, 0.0, 0.0], 1));
    let built = build_classed(&points);
    let mut calls = 0usize;
    let o = run(&Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| calls += 1).unwrap();
    assert_eq!(o.changes.len(), 2, "{}", o.message);
    assert!(calls < 10_000, "{calls} progress calls");
}

#[test]
fn a_clean_sparse_cloud_is_not_noise() {
    let mut seed = 3;
    // Half a point a square metre, in a jittered pattern.
    let points: Vec<([f64; 3], u8)> = (0..2500).map(|i| ([f64::from(i % 50) * 1.414 + (rnd(&mut seed) - 0.5) * 0.14, f64::from(i / 50) * 1.414 + (rnd(&mut seed) - 0.5) * 0.14, 0.0], 1)).collect();
    let built = build_classed(&points);
    let o = run(&Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    assert!(o.changes.len() < 25, "{} of 2500 called noise", o.changes.len());
}

#[test]
fn a_cloud_moved_far_away_alone_moves_the_view_with_it() {
    let mut s = Session::new();
    let a = s.scene_open("a.las", small_tree());
    let t = DMat4::from_translation(DVec3::new(512_000.0, 4_649_000.0, 100.0));
    let text: String = [[1.0, 2.0, 0.0], [20.0, 3.0, 0.0], [5.0, 25.0, 1.0]]
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let q = t.transform_point3(DVec3::from_array(*p));
            format!("P{i},{},{},{},{},{},{}\n", p[0], p[1], p[2], q.x, q.y, q.z)
        })
        .collect();
    s.run("georef.paste", &json!({ "text": text })).unwrap();
    s.run("georef.solve", &json!({ "scene": a })).unwrap();
    s.run("analysis.apply", &json!({ "result": 1 })).unwrap();
    let mv = s.take_analyses()[0].0;
    let moved = rebuild_moved(build(&room(1, 800, DVec3::ZERO)), t.to_cols_array(), &mut |_| {}).unwrap();
    let origin = moved.tree.origin;
    s.analysis_done_with(mv, &json!({ "message": "Moved." }).to_string(), Some(moved.tree)).unwrap();
    assert_eq!(s.origin(), origin, "the view's origin follows the cloud");
    assert_eq!(s.scene(a).unwrap().shift, [0.0; 3]);
}

#[test]
fn control_point_files_in_common_forms_are_read() {
    let mut s = Session::new();
    s.scene_open("a.las", small_tree());
    let names = |s: &Session| -> Vec<(String, [f64; 3])> {
        let v: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
        v["controls"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap().to_string(), serde_json::from_value(c["target"].clone()).unwrap())).collect()
    };
    // Numbered points, a description after them.
    s.run("georef.paste", &json!({ "text": "1,512000.5,4649000.5,100.2,fence post\n2,512010.0,4649003.0,100.9\n" })).unwrap();
    assert_eq!(names(&s), vec![("1".to_string(), [512000.5, 4649000.5, 100.2]), ("2".to_string(), [512010.0, 4649003.0, 100.9])]);
    s.run("georef.clear", &Value::Null).unwrap();
    // Point, northing, easting, elevation, description, with its header.
    s.run("georef.paste", &json!({ "text": "P,N,E,Z,D\nCP7,4649000.5,512000.5,100.2,nail\n" })).unwrap();
    assert_eq!(names(&s), vec![("CP7".to_string(), [512000.5, 4649000.5, 100.2])]);
    s.run("georef.clear", &Value::Null).unwrap();
    // Names with spaces, and a line that cannot be read is counted.
    s.run("georef.paste", &json!({ "text": "Point 1, 512000.5, 4649000.5, 100.2\nPoint 2, 512010, 4649003, 100.9\nsomething else\n" })).unwrap();
    assert_eq!(names(&s).iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), vec!["Point 1", "Point 2"]);
    let said: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert!(said.to_string().contains("1 line could not be read"), "{said}");
}

#[test]
fn colouring_works_on_the_cloud_chosen_in_the_survey_panel() {
    let mut s = Session::new();
    s.scene_open("a.las", small_tree());
    let b = s.scene_open("b.las", small_tree());
    s.run("survey.cloud", &json!({ "scene": b })).unwrap();
    s.run("analysis.colour", &json!({ "files": [{ "name": "o.png" }, { "name": "o.pgw", "text": "1 0 0 -1 0.5 2.5" }] })).unwrap();
    assert_eq!(s.take_analyses()[0].1, b);
}

#[test]
fn an_orthophoto_that_misses_a_bare_cloud_leaves_it_bare() {
    let rgba = vec![255u8; 4 * 4 * 3];
    let ortho = Ortho { width: 4, height: 3, rgba: &rgba, world: [1.0, 0.0, 0.0, -1.0, 0.5, 2.5] };
    let mut p = Points::default();
    p.pos.push([500.0, 500.0, 0.0]);
    p.index.push(0);
    let done = colour_points(&mut p, [0.0; 3], &ortho);
    assert_eq!((done.coloured, done.outside), (0, 1));
    assert!(p.rgb.is_empty(), "no colours made up for points the image does not reach");
    let _ = Outcome::default();
}
