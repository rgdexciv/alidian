//! Grids travel inside outcomes and project files as base64 f32 (holes and
//! all), are checked when read, are kept with their results, and are made
//! again when they were too large to keep.

use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Octree};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn small() -> Grid {
    let mut g = Grid::new([10.0, 20.0], [13.0, 22.0], 1.0).unwrap();
    g.set(0, 0, 1.5);
    g.set(2, 1, -4.25);
    g
}

#[test]
fn a_grid_with_holes_round_trips() {
    let g = small();
    let text = serde_json::to_string(&g).unwrap();
    assert!(text.contains("\"f32\""), "{text}");
    let back: Grid = serde_json::from_str(&text).unwrap();
    assert_eq!((back.cols, back.rows, back.cell, back.origin), (3, 2, 1.0, [10.0, 20.0]));
    assert_eq!(back.get(0, 0), Some(1.5));
    assert_eq!(back.get(2, 1), Some(-4.25));
    assert_eq!(back.get(1, 0), None, "a hole stays a hole");
    let o = Outcome { grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    let back: Outcome = serde_json::from_str(&serde_json::to_string(&o).unwrap()).unwrap();
    assert_eq!(back.grids[0].grid.values.len(), 6);
}

#[test]
fn a_damaged_grid_is_refused() {
    let good: Value = serde_json::to_value(small()).unwrap();
    let with = |key: &str, v: Value| {
        let mut g = good.clone();
        g[key] = v;
        serde_json::from_value::<Grid>(g)
    };
    assert!(with("cols", json!(4)).is_err(), "cols × rows must match the values");
    assert!(with("cell", json!(0.0)).is_err());
    assert!(with("cell", json!(-1.0)).is_err());
    assert!(with("origin", json!(["far", 0])).is_err());
    let mut huge = good.clone();
    huge["cols"] = json!(100_000);
    huge["rows"] = json!(100_000);
    assert!(serde_json::from_value::<Grid>(huge).is_err(), "too many cells");
    assert!(with("values", json!({ "f32": "@@@@" })).is_err(), "not base64");
    assert!(with("values", json!([1.0, 2.0])).is_err());
}

fn tree() -> Octree {
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

fn results(s: &Session) -> Vec<Value> {
    let v: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    v["results"].as_array().cloned().unwrap_or_default()
}

/// A finished analysis on the open cloud, giving `grid`.
fn result_with(s: &mut Session, scene: u32, grid: Grid) {
    // A DTM: its grid, when too large to keep, is made again.
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let outcome = Outcome { message: "Made a grid.".into(), undo: Some(4), grids: vec![NamedGrid { name: "DTM".into(), grid }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
}

#[test]
fn results_are_kept_in_the_project_file() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree());
    result_with(&mut s, scene, small());
    // The topic names the grid; it does not carry its cells.
    let topic = results(&s);
    assert_eq!(topic[0]["grids"][0]["name"], "DTM");
    assert!(topic[0]["grids"][0].get("values").is_none());
    assert_eq!(s.result_grid_ascii(topic[0]["id"].as_u64().unwrap() as u32, 0).unwrap().lines().next(), Some("ncols 3"));
    let saved = s.project_json();
    let mut again = Session::new();
    again.project_load(&saved, false).unwrap();
    let back = results(&again);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0]["message"], "Made a grid.");
    assert!(back[0]["undo"].is_null(), "a worker's kept change does not outlive the visit");
    assert_eq!(back[0]["grids"][0]["held"], true);
    assert!(again.result_grid_ascii(back[0]["id"].as_u64().unwrap() as u32, 0).unwrap().contains("-4.25"));
    // The result finds its cloud again when a cloud of that name opens.
    let id = again.scene_open("site.las", tree());
    assert_eq!(results(&again)[0]["scene"], id);
}

#[test]
fn a_large_grid_keeps_only_its_job_and_is_made_again() {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", tree());
    let big = Grid::new([0.0, 0.0], [1001.0, 1000.0], 1.0).unwrap();
    assert!(big.cols * big.rows > 1_000_000);
    result_with(&mut s, scene, big.clone());
    let saved = s.project_json();
    assert!(saved.len() < 100_000, "the big grid's cells are not saved ({} bytes)", saved.len());
    let mut again = Session::new();
    again.project_load(&saved, false).unwrap();
    assert_eq!(results(&again)[0]["grids"][0]["held"], false);
    assert!(again.take_analyses().is_empty());
    // Its cloud opens: the job runs again, and its grid comes back.
    let id = again.scene_open("site.las", tree());
    let queued = again.take_analyses();
    assert_eq!((queued.len(), queued[0].1), (1, id));
    let outcome = Outcome { message: "Made a grid.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: big }], ..Outcome::default() };
    again.analysis_done(queued[0].0, &serde_json::to_string(&outcome).unwrap()).unwrap();
    let back = results(&again);
    assert_eq!(back.len(), 1, "made again into the same result");
    assert_eq!(back[0]["grids"][0]["held"], true);
}
