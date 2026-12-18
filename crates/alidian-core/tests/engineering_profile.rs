//! Profiles: a grid's height along a drawn line as a chart (gaps over holes),
//! and the cloud's points near the line as dots, kept with the result.

use alidian_core::analysis::chart::profile;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn grid(value: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [20.0, 10.0], 0.5).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, value(x, y) as f32);
        }
    }
    g
}

#[test]
fn a_profile_of_a_plane_is_a_straight_line() {
    let g = grid(|x, _| 0.1 * x + 2.0);
    let chart = profile(&g, &[[1.0, 5.0, 0.0], [19.0, 5.0, 0.0]], 0.25).unwrap();
    assert!(chart.breaks.is_empty());
    assert_eq!(chart.line.first().map(|p| p[0]), Some(0.0));
    assert!((chart.line.last().unwrap()[0] - 18.0).abs() < 1e-9);
    for p in &chart.line {
        assert!((p[1] - (0.1 * (1.0 + p[0]) + 2.0)).abs() < 1e-4, "{p:?}");
    }
}

#[test]
fn a_profile_leaves_gaps_over_holes() {
    let g = grid(|x, _| if (8.0..12.0).contains(&x) { f64::NAN } else { 1.0 });
    let chart = profile(&g, &[[1.0, 5.0, 0.0], [19.0, 5.0, 0.0]], 0.25).unwrap();
    assert_eq!(chart.breaks.len(), 1, "one gap");
    assert!(chart.line.iter().all(|p| !(8.0..10.0).contains(&p[0])), "nothing inside the hole");
    assert!(profile(&g, &[[1.0, 5.0, 0.0]], 0.25).is_err(), "a line needs two points");
    assert!(profile(&g, &[[100.0, 100.0, 0.0], [120.0, 100.0, 0.0]], 0.25).unwrap_err().contains("known"));
}

#[test]
fn the_clouds_points_near_a_line_come_as_dots() {
    let points: Vec<[f64; 3]> = (0..4000).map(|i| [f64::from(i % 80) * 0.25, f64::from(i / 80) * 0.25, 3.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let job = Job::Profile { line: vec![[2.0, 5.0, 0.0], [18.0, 5.0, 0.0]], width: 1.0 };
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    let dots = &o.charts[0].dots;
    // Rows at 4.5, 4.75, 5, 5.25, 5.5 (within half a metre), columns 2 to 18.
    assert_eq!(dots.len(), 5 * 65);
    assert!(dots.iter().all(|d| (0.0..=16.0 + 1e-9).contains(&d[0]) && (d[1] - 3.0).abs() < 1e-6));
}

fn objects(s: &Session) -> Vec<Value> {
    serde_json::from_str::<Value>(&s.snapshot("draw")).unwrap()["objects"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_profile_needs_a_line_and_keeps_its_chart() {
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20) * 0.5, 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let outcome = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: grid(|x, _| 0.1 * x) }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    let no = s.run("analysis.profile", &json!({ "result": 1 })).unwrap_err();
    assert!(no.contains("Select a line"), "{no}");
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "l1", "name": "Road", "shape": { "kind": "polyline", "points": [[1.0, 5.0, 0.0], [19.0, 5.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": objects(&s)[0]["id"] })).unwrap();
    s.run("analysis.profile", &json!({ "result": 1, "width": 1.0 })).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let last = topic["results"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["title"], "Profile");
    assert!(last["charts"][0]["line"].as_array().unwrap().len() > 50);
    // The cloud's points near the line come from its worker, onto the same chart.
    let queued = s.take_analyses();
    assert_eq!(queued[0].1, scene);
    s.analysis_done(queued[0].0, &json!({ "message": "Near.", "charts": [{ "title": "", "x": "", "y": "", "line": [], "dots": [[1.0, 0.2], [2.0, 0.3]] }] }).to_string()).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let results = topic["results"].as_array().unwrap();
    assert_eq!(results.len(), 2, "the dots join the profile's result");
    assert_eq!(results[1]["charts"][0]["dots"].as_array().unwrap().len(), 2);
    assert!(s.result_csv(results[1]["id"].as_u64().unwrap() as u32).unwrap().contains("Along"));
}
