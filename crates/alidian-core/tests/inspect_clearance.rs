//! Clearance (the nearest points to a drawn line, and its height above the
//! ground) and encroachment (what stands too high inside a zone, as boxes).

use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn build(points: &[([f64; 3], u8)]) -> Built {
    let mut src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

/// Ground every half metre over x 0..50, y -5..5 at 0 m; a wire at 10 m
/// along y = 0, its own points classed as wire; a tree under it at x = 20
/// reaching 8.5 m.
fn line_site() -> Vec<([f64; 3], u8)> {
    let mut out = Vec::new();
    for i in 0..100 {
        for j in 0..20 {
            out.push(([f64::from(i) * 0.5, f64::from(j) * 0.5 - 5.0, 0.0], 2));
        }
    }
    for i in 0..500 {
        out.push(([f64::from(i) * 0.1, 0.0, 10.0], 14));
    }
    for k in 0..=85 {
        for (dx, dy) in [(0.0, 0.0), (0.3, 0.2), (-0.2, 0.3), (0.2, -0.3)] {
            out.push(([20.0 + dx, dy, f64::from(k) * 0.1], 5));
        }
    }
    out
}

fn job(built: &Built, job: Value) -> Result<Outcome, String> {
    let job: Job = serde_json::from_value(job).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})
}

fn flat(lo: [f64; 2], hi: [f64; 2], z: f32) -> Grid {
    let mut g = Grid::new(lo, hi, 1.0).unwrap();
    g.values.iter_mut().for_each(|v| *v = z);
    g
}

#[test]
fn the_nearest_point_to_a_wire_is_found() {
    let built = build(&line_site());
    let wire = json!([[0.0, 0.0, 10.0], [50.0, 0.0, 10.0]]);
    let o = job(&built, json!({ "kind": "clearance", "name": "Span 4", "line": wire, "reach": 5.0 })).unwrap();
    assert!(o.message.starts_with("Span 4: the nearest point is 1.50 m away, 20.0 m along"), "{}", o.message);
    let chart = &o.charts[0];
    assert_eq!((chart.x.as_str(), chart.y.as_str()), ("Along", "Clearance"));
    let least = chart.line.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    assert!((least - 1.5).abs() < 1e-3, "{least}");
    // With the ground's DTM: the wire's height above it along its path.
    // (A DTM at 2 m: the wire stands 8 m above it.)
    let ground = flat([-1.0, -6.0], [51.0, 6.0], 2.0);
    let o = job(&built, json!({ "kind": "clearance", "name": "Span 4", "line": wire, "reach": 5.0, "ground": ground })).unwrap();
    assert!(o.message.contains("8.00 m above the ground at its lowest"), "{}", o.message);
    assert_eq!(o.charts[1].y, "Above ground");
    // Nothing near: said, not an error.
    let high = json!([[0.0, 0.0, 30.0], [50.0, 0.0, 30.0]]);
    let o = job(&built, json!({ "kind": "clearance", "name": "Span 5", "line": high, "reach": 5.0 })).unwrap();
    assert!(o.message.contains("No point of the cloud comes within 5 m of Span 5"), "{}", o.message);
}

/// Ground every half metre over 30 by 10 m; two trees 6 m tall at x = 5 and
/// x = 20, and a bush 2 m tall at x = 12.
fn zone_site() -> Vec<([f64; 3], u8)> {
    let mut out = Vec::new();
    for i in 0..60 {
        for j in 0..20 {
            out.push(([f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0], 2));
        }
    }
    for (x, top) in [(5.0, 6.0), (20.0, 6.0), (12.0, 2.0)] {
        for k in 1..=(top * 10.0) as i32 {
            for (dx, dy) in [(0.0, 0.0), (0.4, 0.4), (-0.4, 0.4), (0.4, -0.4), (-0.4, -0.4)] {
                out.push(([x + dx, 5.0 + dy, f64::from(k) * 0.1], 5));
            }
        }
    }
    out
}

#[test]
fn two_trees_in_a_zone_become_two_boxes() {
    let built = build(&zone_site());
    let zone = json!([[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [0.0, 10.0]]);
    let o = job(&built, json!({ "kind": "encroachment", "name": "Corridor", "polygon": zone, "above": 3.0 })).unwrap();
    assert_eq!(o.boxes.len(), 2, "{:?}", o.boxes);
    for b in &o.boxes {
        assert!((b.height - 6.0).abs() < 0.01, "{b:?}");
        assert!(b.center[2] > 3.0 && b.center[2] < 6.5, "{b:?}");
    }
    assert!(o.message.starts_with("2 encroachments in Corridor, more than 3 m above the ground"), "{}", o.message);
    // The same with the ground's DTM.
    let o = job(&built, json!({ "kind": "encroachment", "name": "Corridor", "polygon": zone, "above": 3.0, "ground": flat([-1.0, -1.0], [31.0, 11.0], 0.0) })).unwrap();
    assert_eq!(o.boxes.len(), 2);
    // In the session: the boxes are drawn, labelled Encroachment, with their heights.
    let mut s = Session::new();
    let scene = s.scene_open("site.las", built.tree.clone());
    assert!(s.run("analysis.encroachment", &json!({ "scene": scene, "above": 3.0 })).unwrap_err().contains("polygon"));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "z", "name": "Corridor", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 10.0, 0.0], [0.0, 10.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "z" })).unwrap();
    s.run("analysis.encroachment", &json!({ "scene": scene, "above": 3.0 })).unwrap();
    let queued = s.take_analyses();
    let o = run(&serde_json::from_str(&queued[0].2).unwrap(), &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    s.analysis_done(queued[0].0, &serde_json::to_string(&o).unwrap()).unwrap();
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let boxes: Vec<&Value> = project["objects"].as_array().unwrap().iter().filter(|o| o["label"] == "encroachment").collect();
    assert_eq!(boxes.len(), 2, "{}", project["objects"]);
    assert_eq!(boxes[0]["shape"]["kind"], "cuboid");
    assert!((boxes[0]["attrs"]["height"].as_f64().unwrap() - 6.0).abs() < 0.01);
}

#[test]
fn clearance_needs_a_line_and_takes_a_dtm() {
    let built = build(&line_site());
    let mut s = Session::new();
    let scene = s.scene_open("site.las", built.tree.clone());
    assert!(s.run("analysis.clearance", &json!({ "scene": scene })).unwrap_err().contains("line"));
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job_id = s.take_analyses()[0].0;
    let made = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: flat([-1.0, -6.0], [51.0, 6.0], 0.0) }], ..Outcome::default() };
    s.analysis_done(job_id, &serde_json::to_string(&made).unwrap()).unwrap();
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "w", "name": "Span 4", "shape": { "kind": "polyline", "points": [[0.0, 0.0, 10.0], [50.0, 0.0, 10.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "w" })).unwrap();
    s.run("analysis.clearance", &json!({ "scene": scene, "reach": 4.0, "ground": { "result": 1 } })).unwrap();
    let queued: Value = serde_json::from_str(&s.take_analyses()[0].2).unwrap();
    assert_eq!(queued["kind"], "clearance");
    assert_eq!(queued["reach"], 4.0);
    assert!(queued["ground"].is_object(), "the DTM goes along");
}
