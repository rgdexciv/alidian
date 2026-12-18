//! Powerlines: wires found as long thin clusters high above the ground,
//! fitted with catenaries between their ends, with their sag.

use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// Ground every metre over 70 by 30 m at 0 m; poles 12.5 m tall at x = 0 and
/// x = 60; between them, along y = each of `ys`, a wire hanging as a
/// catenary of parameter 200 m from 12 m at the poles: its sag 2.254 m.
fn span(ys: &[f64]) -> Built {
    let mut points: Vec<[f64; 3]> = Vec::new();
    for i in -5..65 {
        for j in 0..30 {
            points.push([f64::from(i), f64::from(j), 0.0]);
        }
    }
    for x in [0.0, 60.0] {
        for k in 1..=125 {
            for a in 0..6 {
                let t = f64::from(a) * std::f64::consts::TAU / 6.0;
                points.push([x + 0.15 * t.cos(), 10.4 + 0.15 * t.sin(), f64::from(k) * 0.1]);
            }
        }
    }
    let k = 200.0;
    let low = 12.0 - k * ((30.0f64 / k).cosh() - 1.0);
    for y in ys {
        for i in 0..=600 {
            let x = f64::from(i) * 0.1;
            points.push([x, *y, low + k * (((x - 30.0) / k).cosh() - 1.0)]);
        }
    }
    octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn wires(built: &Built) -> Outcome {
    let job: Job = serde_json::from_value(json!({ "kind": "wires", "name": "Line 7", "polygon": [[-5.0, 0.0], [65.0, 0.0], [65.0, 30.0], [-5.0, 30.0]], "above": 3.0 })).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap()
}

fn value(shape: &alidian_core::analysis::extract::FoundShape, key: &str) -> f64 {
    shape.values.iter().find(|(k, _)| k == key).map(|(_, v)| *v).unwrap_or_else(|| panic!("no {key}: {:?}", shape.values))
}

#[test]
fn a_hanging_wire_has_its_sag() {
    let o = wires(&span(&[10.0]));
    assert_eq!(o.shapes.len(), 1, "{}", o.message);
    let w = &o.shapes[0];
    assert_eq!(w.kind, "wire");
    assert!((value(w, "sag") - 2.254).abs() < 0.02, "{:?}", w.values);
    assert!((value(w, "span") - 60.0).abs() < 0.3, "{:?}", w.values);
    assert!((value(w, "clearance") - 9.746).abs() < 0.05, "{:?}", w.values);
    // The curve runs from pole to pole along the wire, at its heights.
    let (first, last) = (w.points[0], *w.points.last().unwrap());
    assert!((first[0] - 0.0).abs() < 0.5 && (last[0] - 60.0).abs() < 0.5 || (last[0] - 0.0).abs() < 0.5 && (first[0] - 60.0).abs() < 0.5, "{first:?} {last:?}");
    assert!(w.points.iter().all(|p| (p[1] - 10.0).abs() < 0.05));
    let middle = w.points.iter().min_by(|a, b| (a[0] - 30.0).abs().total_cmp(&(b[0] - 30.0).abs())).unwrap();
    assert!((middle[2] - 9.746).abs() < 0.05, "{middle:?}");
    assert!(o.message.starts_with("Line 7: 1 wire, its sag 2.25 m"), "{}", o.message);
}

#[test]
fn two_wires_side_by_side_are_fitted_apart() {
    let o = wires(&span(&[10.0, 10.8]));
    assert_eq!(o.shapes.len(), 2, "{}", o.message);
    for w in &o.shapes {
        assert!((value(w, "sag") - 2.254).abs() < 0.03, "{:?}", w.values);
        let y = w.points[0][1];
        assert!(w.points.iter().all(|p| (p[1] - y).abs() < 0.05), "one wire each");
    }
}

#[test]
fn wires_are_drawn_with_their_sag() {
    let built = span(&[10.0]);
    let mut s = Session::new();
    let scene = s.scene_open("line.las", built.tree.clone());
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "z", "name": "Line 7", "shape": { "kind": "polygon", "points": [[-5.0, 0.0, 0.0], [65.0, 0.0, 0.0], [65.0, 30.0, 0.0], [-5.0, 30.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "z" })).unwrap();
    s.run("analysis.wires", &json!({ "scene": scene, "above": 3.0 })).unwrap();
    let queued = s.take_analyses();
    let o = run(&serde_json::from_str(&queued[0].2).unwrap(), &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    s.analysis_done(queued[0].0, &serde_json::to_string(&o).unwrap()).unwrap();
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let wire = project["objects"].as_array().unwrap().iter().find(|o| o["label"] == "wire").expect("a wire").clone();
    assert_eq!(wire["shape"]["kind"], "polyline");
    assert!((wire["attrs"]["sag"].as_f64().unwrap() - 2.254).abs() < 0.02);
}

#[test]
fn a_deep_sag_is_a_catenary_not_a_parabola() {
    // A wire between towers 40 m apart, hung from 30 m with a catenary of
    // parameter 20 m: its sag 20 (cosh 1 - 1) = 10.86 m.
    let mut points: Vec<[f64; 3]> = Vec::new();
    for i in -5..45 {
        for j in 0..20 {
            points.push([f64::from(i), f64::from(j), 0.0]);
        }
    }
    let k = 20.0;
    let low = 30.0 - k * ((20.0f64 / k).cosh() - 1.0);
    for i in 0..=400 {
        let x = f64::from(i) * 0.1;
        points.push([x, 10.0, low + k * (((x - 20.0) / k).cosh() - 1.0)]);
    }
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let job: Job = serde_json::from_value(json!({ "kind": "wires", "name": "Crossing", "polygon": [[-5.0, 0.0], [45.0, 0.0], [45.0, 20.0], [-5.0, 20.0]], "above": 3.0 })).unwrap();
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    assert_eq!(o.shapes.len(), 1, "{}", o.message);
    assert!((value(&o.shapes[0], "sag") - 10.862).abs() < 0.05, "{:?}", o.shapes[0].values);
    assert!((value(&o.shapes[0], "catenary") - 20.0).abs() < 0.2, "{:?}", o.shapes[0].values);
}
