//! The Tracking review's fixes: coverage on every side of the other scan,
//! a tolerance finer than the scans' noise said, clouds moved or closed
//! during a change detection, a zone the scan never reached, a bounded
//! number of held changes, fast colours, and the report's warnings.

use alidian_core::analysis::track::Occupancy;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, Outcome};
use alidian_core::color::Mode;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};
use std::time::Instant;

/// Ground every 0.25 m over x `x0..x1`, y `y0..y1`, at height `z` (plus a
/// small wobble of `noise` metres when asked for).
fn ground(x0: f64, x1: f64, y0: f64, y1: f64, z: f64, noise: f64, seed: u64) -> Built {
    let step = if noise > 0.0 { 0.05 } else { 0.25 };
    let (nx, ny) = (((x1 - x0) / step).round() as i64, ((y1 - y0) / step).round() as i64);
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut wobble = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((state >> 33) as f64 / (1u64 << 31) as f64 - 0.5) * 2.0 * noise
    };
    let mut p = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            p.push([x0 + i as f64 * step + 0.1, y0 + j as f64 * step + 0.1, z + wobble()]);
        }
    }
    octree::build(&mut MemSource::new(p), &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn open(s: &mut Session, name: &str, b: &Built) -> u32 {
    let id = s.scene_open(name, b.tree.clone());
    for (k, chunk) in b.chunks.iter().enumerate() {
        s.node_load(id, k as u32, chunk.clone());
    }
    id
}

/// Run one queued job of the chain against its cloud.
fn step(s: &mut Session, job: u32, spec: &str, built: &Built) {
    let spec: Job = serde_json::from_str(spec).unwrap();
    match run(&spec, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}) {
        Ok(o) => s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap(),
        Err(why) => s.analysis_failed(job, &why),
    }
}

/// Run the queued jobs until none is left.
fn drive(s: &mut Session, clouds: &[(u32, &Built)]) {
    for _ in 0..10 {
        let queued = s.take_analyses();
        if queued.is_empty() {
            return;
        }
        for (job, scene, spec) in queued {
            let built = clouds.iter().find(|(id, _)| *id == scene).map(|(_, b)| *b).expect("a known cloud");
            step(s, job, &spec, built);
        }
    }
}

fn results(s: &Session) -> Vec<Value> {
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    all["results"].as_array().cloned().unwrap_or_default()
}

fn change(s: &Session) -> Value {
    results(s).into_iter().rev().find(|r| r["title"] == "Change detection").expect("a change detection")
}

fn detect(earlier: &Built, later: &Built, tolerance: f64) -> String {
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", earlier);
    let b = open(&mut s, "week 2.las", later);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": tolerance })).unwrap();
    drive(&mut s, &[(a, earlier), (b, later)]);
    let r = change(&s);
    assert_eq!(r["failed"], false, "{}", r["message"]);
    r["message"].as_str().unwrap().to_string()
}

#[test]
fn points_west_or_south_of_the_other_scan_are_not_covered() {
    let whole = ground(0.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0);
    // The earlier scan saw only the east half, then only the north half.
    for half in [ground(10.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0), ground(0.0, 20.0, 10.0, 20.0, 0.0, 0.0, 0)] {
        let message = detect(&half, &whole, 0.1);
        // At most the one column at the seam, 25 cm off, which the reach's rounding may take in.
        let count = |after: &str| -> u64 { message.split(after).nth(1).and_then(|m| m.split(' ').next()).and_then(|n| n.parse().ok()).unwrap_or(u64::MAX) };
        assert!(count("within 0.1 m: ") <= 80, "{message}");
        assert!(count("unchanged in week 2.las, 3200 in week 1.las; ") >= 3120, "{message}");
    }
    // A scan a kilometre west of the other shares nothing.
    let message = detect(&ground(1000.0, 1020.0, 0.0, 20.0, 0.0, 0.0, 0), &whole, 0.1);
    assert!(message.contains("0 points added") && message.contains("0 points removed"), "{message}");
}

#[test]
fn a_tolerance_finer_than_the_noise_is_said() {
    let (earlier, later) = (ground(0.0, 5.0, 0.0, 5.0, 0.0, 0.03, 1), ground(0.0, 5.0, 0.0, 5.0, 0.0, 0.03, 2));
    let message = detect(&earlier, &later, 0.02);
    assert!(message.contains("finer than the scans' noise or spacing"), "{message}");
    // A real change among unchanged ground is not called noise.
    let flat = ground(0.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0);
    let message = detect(&flat, &raised(), 0.1);
    assert!(message.contains("400 points added") && message.contains("400 points removed"), "{message}");
    assert!(!message.contains("finer than"), "{message}");
}

/// Ground every 0.25 m over 20 m by 20 m with a 5 m square raised a metre.
fn raised() -> Built {
    let mut p = Vec::new();
    for i in 0..80 {
        for j in 0..80 {
            let (x, y) = (f64::from(i) * 0.25 + 0.1, f64::from(j) * 0.25 + 0.1);
            let z = if (5.0..10.0).contains(&x) && (5.0..10.0).contains(&y) { 1.0 } else { 0.0 };
            p.push([x, y, z]);
        }
    }
    octree::build(&mut MemSource::new(p), &BuildOpts::default(), &mut |_| {}).unwrap()
}

/// Register `moving` onto `fixed` and move it half a metre up.
fn move_up(s: &mut Session, moving: u32, fixed: u32, tree: &Built) {
    s.run("analysis.register", &json!({ "moving": moving, "fixed": fixed })).unwrap();
    let sample = s.take_analyses()[0].0;
    s.analysis_done(sample, &serde_json::to_string(&Outcome { points: vec![[0.0, 0.0, 0.0]; 20], ..Outcome::default() }).unwrap()).unwrap();
    let fit = s.take_analyses()[0].0;
    let shift = glam::DMat4::from_translation(glam::DVec3::new(0.0, 0.0, 0.5)).to_cols_array();
    s.analysis_done(fit, &serde_json::to_string(&Outcome { message: "Fitted.".into(), transform: Some(shift), ..Outcome::default() }).unwrap()).unwrap();
    let fitted = results(s).last().unwrap()["id"].clone();
    s.run("analysis.apply", &json!({ "result": fitted })).unwrap();
    let mv = s.take_analyses()[0].0;
    s.analysis_done_with(mv, &serde_json::to_string(&Outcome { message: "Moved.".into(), ..Outcome::default() }).unwrap(), Some(tree.tree.clone())).unwrap();
}

#[test]
fn a_cloud_moved_or_closed_during_the_chain_stops_it() {
    let site = ground(0.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0);
    // Moved while the later scan is read.
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &site);
    let b = open(&mut s, "week 2.las", &site);
    let c = open(&mut s, "control.las", &site);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    let (job, _, spec) = s.take_analyses().remove(0);
    step(&mut s, job, &spec, &site);
    let (two, _, two_spec) = s.take_analyses().remove(0);
    move_up(&mut s, a, c, &site);
    step(&mut s, two, &two_spec, &site);
    let r = change(&s);
    assert_eq!(r["failed"], true, "{r}");
    assert!(r["message"].as_str().unwrap().contains("moved or closed"), "{r}");
    assert!(s.take_analyses().is_empty(), "no third step");
    // Closed, and another file opened in its place.
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &site);
    let b = open(&mut s, "week 2.las", &site);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    let (job, _, spec) = s.take_analyses().remove(0);
    step(&mut s, job, &spec, &site);
    let (two, _, two_spec) = s.take_analyses().remove(0);
    s.scene_close(a);
    let other = open(&mut s, "another site.las", &site);
    assert_eq!(other, a, "the slot is used again");
    step(&mut s, two, &two_spec, &site);
    let r = change(&s);
    assert_eq!(r["failed"], true, "{r}");
    assert!(s.take_analyses().is_empty(), "no third step on another site");
    assert_ne!(s.color_mode(), Mode::Change);
}

#[test]
fn a_cloud_moved_after_the_chain_lets_its_colours_go() {
    let site = ground(0.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0);
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &site);
    let b = open(&mut s, "week 2.las", &site);
    let c = open(&mut s, "control.las", &site);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    drive(&mut s, &[(a, &site), (b, &site)]);
    assert_eq!(s.color_mode(), Mode::Change);
    // The earlier scan moves: the change, filed under the later, no longer holds.
    move_up(&mut s, a, c, &site);
    assert_eq!(change(&s)["stale"], true);
    assert_ne!(s.color_mode(), Mode::Change);
    assert!(s.run("analysis.change_show", &json!({ "result": change(&s)["id"] })).is_err(), "its colours were let go");
    // The report says so, naming both scans: either may be the one that moved.
    let html = s.report_html("2026-12-16", None);
    assert!(html.contains("Measured before week 1.las or week 2.las moved: its figures no longer hold"), "the report warns of the stale change");
}

#[test]
fn the_earlier_scan_closed_and_opened_again_still_counts() {
    let site = ground(0.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0);
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &site);
    let b = open(&mut s, "week 2.las", &site);
    let c = open(&mut s, "control.las", &site);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    drive(&mut s, &[(a, &site), (b, &site)]);
    assert_eq!(change(&s)["stale"], false);
    // The earlier scan is closed, opened again, and moved: the change no longer holds.
    s.scene_close(a);
    let a = open(&mut s, "week 1.las", &site);
    move_up(&mut s, a, c, &site);
    assert_eq!(change(&s)["stale"], true);
}

#[test]
fn removing_the_shown_change_lets_its_mode_go() {
    let site = ground(0.0, 20.0, 0.0, 20.0, 0.0, 0.0, 0);
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &site);
    let b = open(&mut s, "week 2.las", &site);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    drive(&mut s, &[(a, &site), (b, &site)]);
    assert_eq!(s.color_mode(), Mode::Change);
    s.run("analysis.remove", &json!({ "result": change(&s)["id"] })).unwrap();
    assert_ne!(s.color_mode(), Mode::Change);
}

#[test]
fn only_the_newest_changes_keep_their_colours() {
    let site = ground(0.0, 10.0, 0.0, 10.0, 0.0, 0.0, 0);
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &site);
    let b = open(&mut s, "week 2.las", &site);
    for _ in 0..3 {
        s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
        drive(&mut s, &[(a, &site), (b, &site)]);
    }
    let ids: Vec<Value> = results(&s).into_iter().filter(|r| r["title"] == "Change detection").map(|r| r["id"].clone()).collect();
    assert_eq!(ids.len(), 3);
    // The oldest's colours were let go; the two newest can be shown.
    assert!(s.run("analysis.change_show", &json!({ "result": ids[0] })).unwrap_err().contains("not held"));
    s.run("analysis.change_show", &json!({ "result": ids[1] })).unwrap();
    s.run("analysis.change_show", &json!({ "result": ids[2] })).unwrap();
}

#[test]
fn a_zone_the_scan_never_reached_is_not_known() {
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 1.0).unwrap();
    g.values.iter_mut().for_each(|v| *v = 0.0);
    // The scan lies a hundred metres off the design.
    let away = ground(100.0, 120.0, 0.0, 20.0, 0.0, 0.0, 0);
    let zone = vec![("Slab".to_string(), vec![[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]])];
    let o = alidian_core::analysis::track::progress(&MemoryCloud::new(&away.tree, &away.chunks), &zone, 0.05, Some(&g), "DTM", &mut |_| {}).unwrap();
    assert_eq!(o.tables[0].rows[0][3], "not known", "{:?}", o.tables[0].rows);
    assert!(o.message.contains("Slab not known (no points of the scan there)"), "{}", o.message);
}

#[test]
fn colours_are_answered_quickly() {
    // A sheet of a million voxels of 5 cm, and as many columns.
    let mut o = Occupancy::default();
    o.origin = [0.0, 0.0, 0.0];
    o.voxel = 0.05;
    o.filled = (0..1000u64).flat_map(|i| (0..1000u64).map(move |j| (i << 42) | (j << 21) | 10)).collect();
    o.covered = (0..1000u64).flat_map(|i| (0..1000u64).map(move |j| (i << 32) | j)).collect();
    let t = Instant::now();
    let (mut same, mut away) = (0, 0);
    for n in 0..100_000u32 {
        let (x, y) = (f64::from(n % 400) * 0.1 + 1.0, f64::from(n / 400) * 0.1 + 1.0);
        // On the sheet, then past its east edge.
        same += usize::from(o.holds([x, y, 0.52]));
        away += usize::from(!o.covers([x + 60.0, y, 0.52]));
    }
    let took = t.elapsed().as_secs_f64();
    assert_eq!((same, away), (100_000, 100_000));
    assert!(took < LIMIT, "took {took:.2} s");
}

/// A debug build beside the other tests: the searches before took several times this.
const LIMIT: f64 = 5.0;
