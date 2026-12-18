//! Progress: per zone, the share of a design surface the new scan reaches
//! within a tolerance.

use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// A slab designed flat at 10 m over 20 by 20 m, in 1 m cells.
fn design() -> Grid {
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 1.0).unwrap();
    g.values.iter_mut().for_each(|v| *v = 10.0);
    g
}

/// The new scan: the west half poured to the design, the east half still
/// half a metre short.
fn scan() -> Built {
    let points: Vec<[f64; 3]> = (0..6400)
        .map(|i| {
            let (x, y) = (f64::from(i % 80) * 0.25 + 0.1, f64::from(i / 80) * 0.25 + 0.1);
            [x, y, if x < 10.0 { 10.01 } else { 9.5 }]
        })
        .collect();
    octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap()
}

const WHOLE: [[f64; 2]; 4] = [[0.0, 0.0], [20.0, 0.0], [20.0, 20.0], [0.0, 20.0]];
const WEST: [[f64; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 20.0], [0.0, 20.0]];
const AWAY: [[f64; 2]; 4] = [[100.0, 0.0], [110.0, 0.0], [110.0, 10.0], [100.0, 10.0]];

fn rows(o: &Outcome) -> Vec<Vec<String>> {
    o.tables[0].rows.clone()
}

#[test]
fn progress_is_the_share_of_the_surface_reached() {
    let built = scan();
    let job: Job = serde_json::from_value(json!({ "kind": "progress", "zones": [["Slab", WHOLE], ["West bay", WEST], ["Car park", AWAY]], "tolerance": 0.05, "surface": design(), "label": "DTM of design.las (result 1)" })).unwrap();
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    let r = rows(&o);
    // Columns: zone, design cells, reached, share, mean above the design.
    assert_eq!(r[0][..4], ["Slab", "400", "200", "50.0%"]);
    assert_eq!(r[1][..4], ["West bay", "200", "200", "100.0%"]);
    assert_eq!(r[2][1], "0");
    assert_eq!(r[2][3], "not known");
    assert!(o.message.starts_with("Progress against DTM of design.las (result 1), within ±0.05 m: Slab 50.0%, West bay 100.0%, Car park not known"), "{}", o.message);
}

#[test]
fn a_zone_off_the_design_is_not_known() {
    let built = scan();
    let job: Job = serde_json::from_value(json!({ "kind": "progress", "zones": [["Car park", AWAY]], "tolerance": 0.05, "surface": design() })).unwrap();
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    assert_eq!(rows(&o)[0][3], "not known");
    // A tolerance of nothing is refused.
    let job: Job = serde_json::from_value(json!({ "kind": "progress", "zones": [["Slab", WHOLE]], "tolerance": 0.0, "surface": design() })).unwrap();
    assert!(run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap_err().contains("tolerance"));
}

#[test]
fn progress_runs_over_the_selected_zones() {
    let built = scan();
    let mut s = Session::new();
    let design_cloud = s.scene_open("design.las", built.tree.clone());
    s.run("analysis.run", &json!({ "scene": design_cloud, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: design() }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    let now = s.scene_open("week 12.las", built.tree.clone());
    assert!(s.run("analysis.progress", &json!({ "scene": now, "result": 1, "tolerance": 0.05 })).unwrap_err().contains("polygon"));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    let ring = |r: [[f64; 2]; 4]| r.iter().map(|p| [p[0], p[1], 10.0]).collect::<Vec<_>>();
    v["objects"] = json!([
        { "id": "a", "name": "Slab", "shape": { "kind": "polygon", "points": ring(WHOLE) } },
        { "id": "b", "name": "West bay", "shape": { "kind": "polygon", "points": ring(WEST) } }
    ]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "a" })).unwrap();
    s.run("draw.select", &json!({ "id": "b", "add": true })).unwrap();
    s.run("analysis.progress", &json!({ "scene": now, "result": 1, "tolerance": 0.05 })).unwrap();
    let queued: Value = serde_json::from_str(&s.take_analyses()[0].2).unwrap();
    assert_eq!(queued["kind"], "progress");
    assert_eq!(queued["zones"].as_array().unwrap().len(), 2);
    assert_eq!(queued["label"], "DTM of design.las (result 1)");
    assert!(queued["surface"].is_object());
}
