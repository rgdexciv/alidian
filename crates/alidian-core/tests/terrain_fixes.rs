//! What the Terrain review found: spikes in sparse ground, traced lines
//! burned back in, noisy fine breaklines, far noise stretching grids, slow
//! contours, results not kept, refills that run any job on any namesake,
//! grids scanned on every update, and lines without a total bound.

use alidian_core::analysis::contour::contours;
use alidian_core::analysis::edges::breaklines;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built, Octree};
use alidian_core::session::Session;
use serde_json::{json, Value};
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() - 6.0
    }
}

fn build(points: &[([f64; 3], u8)]) -> Built {
    let mut src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn dtm(built: &Built, cell: f64) -> Result<Grid, String> {
    let o = run(&Job::Dtm { cell, fill: 0.0, breaklines: vec![] }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})?;
    Ok(o.grids.into_iter().next().ok_or("no grid")?.grid)
}

#[test]
fn sparse_noisy_ground_makes_no_spikes() {
    for density in [0.7, 1.5] {
        let mut rng = Rng(42);
        let pts: Vec<([f64; 3], u8)> = (0..(100.0 * 100.0 * density) as usize).map(|_| ([rng.next() * 100.0, rng.next() * 100.0, 100.0 + 0.03 * rng.normal()], 2)).collect();
        let g = dtm(&build(&pts), 1.0).unwrap();
        let worst = g.values.iter().filter(|v| !v.is_nan()).map(|v| (f64::from(*v) - 100.0).abs()).fold(0.0, f64::max);
        assert!(worst < 0.25, "{density}/m²: worst {worst:.3} m off flat ground");
    }
}

#[test]
fn far_noise_does_not_stretch_the_grids() {
    let mut pts: Vec<([f64; 3], u8)> = (0..10_000).map(|i| ([f64::from(i % 100), f64::from(i / 100), 1.0], 2)).collect();
    pts.push(([5000.0, 5000.0, 1.0], 7));
    let built = build(&pts);
    let g = dtm(&built, 1.0).unwrap();
    assert!(g.cols <= 101 && g.rows <= 101, "{} x {}", g.cols, g.rows);
    let dsm = run(&Job::Dsm { cell: 1.0 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    assert!(dsm.grids[0].grid.cols <= 101);
}

fn flat_noisy(cols: usize, cell: f64, roughness: f64, seed: u64) -> Grid {
    let mut rng = Rng(seed);
    let mut g = Grid::new([0.0, 0.0], [cols as f64 * cell, cols as f64 * cell], cell).unwrap();
    for v in g.values.iter_mut() {
        *v = (10.0 + roughness * rng.normal()) as f32;
    }
    g
}

#[test]
fn a_fine_noisy_dtm_traces_no_breaklines() {
    let lines = breaklines(&flat_noisy(400, 0.25, 0.03, 7), 20.0);
    assert!(lines.is_empty(), "{} lines on flat rough ground", lines.len());
}

#[test]
fn contours_of_a_big_grid_are_quick_and_refused_early() {
    // 1,000 by 1,000 cells falling 50 m: a 0.5 m interval makes 100 levels.
    let mut g = Grid::new([0.0, 0.0], [1000.0, 1000.0], 1.0).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, (0.03 * x + 0.02 * y + (x * 0.05).sin()) as f32);
        }
    }
    let t = Instant::now();
    let lines = contours(&g, 0.5, 2.5).unwrap();
    assert!(!lines.is_empty());
    assert!(t.elapsed().as_secs_f64() < 15.0, "took {:.1} s (debug build)", t.elapsed().as_secs_f64());
    // Rough flat ground at a fine interval: refused, saying how many it would make.
    let rough = flat_noisy(1000, 1.0, 0.5, 3);
    let t = Instant::now();
    let no = contours(&rough, 0.1, 0.5).unwrap_err();
    assert!(no.contains("more than"), "{no}");
    assert!(t.elapsed().as_secs_f64() < 15.0, "refused after {:.1} s", t.elapsed().as_secs_f64());
}

fn tree(n: usize) -> Octree {
    let points: Vec<[f64; 3]> = (0..n).map(|i| [(i % 20) as f64, (i / 20) as f64, 0.0]).collect();
    octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

fn results(s: &Session) -> Vec<Value> {
    serde_json::from_str::<Value>(&s.snapshot("analysis")).unwrap()["results"].as_array().cloned().unwrap_or_default()
}

fn with_grid(s: &mut Session, scene: u32, kind: &str, grid: Grid) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": kind } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "Made.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
}

#[test]
fn traced_breaklines_are_not_burned_into_the_next_dtm() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree(400));
    let mut ridge = Grid::new([0.0, 0.0], [20.0, 15.0], 0.5).unwrap();
    for r in 0..ridge.rows {
        for c in 0..ridge.cols {
            let [x, _] = ridge.centre(c, r);
            ridge.set(c, r, (5.0 - 0.5 * (x - 10.0).abs()) as f32);
        }
    }
    with_grid(&mut s, scene, "dtm", ridge);
    s.run("analysis.breaklines", &json!({ "result": 1 })).unwrap();
    s.run("analysis.dtm", &json!({ "scene": scene })).unwrap();
    let job: Value = serde_json::from_str(&s.take_analyses()[0].2).unwrap();
    assert_eq!(job["breaklines"], json!([]), "only lines drawn by hand are burned in");
}

#[test]
fn a_saved_project_cannot_start_jobs_and_finds_only_its_own_cloud() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree(400));
    let big = Grid::new([0.0, 0.0], [1001.0, 1000.0], 1.0).unwrap();
    with_grid(&mut s, scene, "dtm", big);
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    // A crafted result: a classification with a dropped grid.
    let mut crafted = v["results"][0].clone();
    crafted["id"] = json!(9);
    crafted["job"] = json!({ "kind": "classify" });
    v["results"].as_array_mut().unwrap().push(crafted);
    let mut again = Session::new();
    again.project_load(&v.to_string(), false).unwrap();
    // Another site's scan of the same name: not this result's cloud.
    again.scene_open("site.las", tree(800));
    assert!(again.take_analyses().is_empty(), "nothing runs on a namesake");
    // Its own cloud: only the DTM is made again, never the crafted job.
    let mut third = Session::new();
    third.project_load(&v.to_string(), false).unwrap();
    third.scene_open("site.las", tree(400));
    let queued = third.take_analyses();
    assert_eq!(queued.len(), 1);
    assert!(queued[0].2.contains("\"dtm\""), "{}", queued[0].2);
    // Done: nothing else is started, though the crafted result also lacks its grid.
    let big = Grid::new([0.0, 0.0], [1001.0, 1000.0], 1.0).unwrap();
    let o = Outcome { message: "Made again.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: big }], ..Outcome::default() };
    third.analysis_done(queued[0].0, &serde_json::to_string(&o).unwrap()).unwrap();
    assert!(third.take_analyses().is_empty(), "the crafted classification never runs");
}

#[test]
fn opening_another_project_hides_the_surface() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree(400));
    let mut g = Grid::new([0.0, 0.0], [10.0, 10.0], 1.0).unwrap();
    g.set(0, 0, 1.0);
    g.set(1, 0, 1.0);
    g.set(0, 1, 1.0);
    g.set(1, 1, 1.0);
    with_grid(&mut s, scene, "dtm", g);
    s.run("analysis.show", &json!({ "result": 1 })).unwrap();
    let key = s.surface_key();
    let empty = Session::new().project_json();
    s.project_load(&empty, false).unwrap();
    assert!(s.surface_draw().is_none());
    assert_ne!(s.surface_key(), key, "the view drops the old surface");
}

#[test]
fn the_surface_is_not_rebuilt_for_a_look_change_that_keeps_its_colours() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree(400));
    let mut g = Grid::new([0.0, 0.0], [10.0, 10.0], 1.0).unwrap();
    g.values.iter_mut().for_each(|v| *v = 1.0);
    with_grid(&mut s, scene, "dtm", g);
    s.run("analysis.show", &json!({ "result": 1 })).unwrap();
    let key = s.surface_key();
    s.run("look.edl", &json!({ "strength": 0.5 })).unwrap();
    s.run("look.point_size", &json!({ "px": 3 })).unwrap();
    assert_eq!(s.surface_key(), key);
}

#[test]
fn lines_have_a_bound_across_runs() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree(400));
    let mut g = Grid::new([0.0, 0.0], [300.0, 300.0], 1.0).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, (0.2 * x + 3.0 * (y * 0.3).sin()) as f32);
        }
    }
    with_grid(&mut s, scene, "dtm", g);
    let mut refused = None;
    let mut runs = 0;
    for _ in 0..60 {
        match s.run("analysis.contours", &json!({ "result": 1, "minor": 0.25, "major": 1.0 })) {
            Ok(_) => runs += 1,
            Err(e) => {
                refused = Some(e);
                break;
            }
        }
    }
    let no = refused.expect("refused before the drawing grows without end");
    assert!(runs >= 2, "each run alone fits: {runs} ran before \"{no}\"");
    assert!(no.contains("already holds"), "{no}");
    let _ = results(&s);
}
