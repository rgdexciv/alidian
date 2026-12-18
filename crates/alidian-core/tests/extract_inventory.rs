//! Inventory: poles, signs and trees found standing above the ground, told
//! apart by their shape, and drawn as labelled boxes with height and width.

use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// Ground every half metre over 40 by 20 m; a pole 8 m tall at x = 5, a
/// sign 2.6 m tall at x = 15 (a thin post, a panel 0.8 m wide on top), and a
/// tree 6 m tall at x = 28 (a trunk, a crown 4 m across).
fn street() -> Built {
    let mut points: Vec<([f64; 3], u8)> = Vec::new();
    for i in 0..80 {
        for j in 0..40 {
            points.push(([f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0], 2));
        }
    }
    let ring = |cx: f64, cy: f64, r: f64, z: f64, out: &mut Vec<([f64; 3], u8)>| {
        for k in 0..8 {
            let a = f64::from(k) * std::f64::consts::FRAC_PI_4;
            out.push(([cx + r * a.cos(), cy + r * a.sin(), z], 1));
        }
    };
    for k in 1..=80 {
        ring(5.0, 10.0, 0.12, f64::from(k) * 0.1, &mut points);
    }
    for k in 1..=20 {
        ring(15.0, 10.0, 0.05, f64::from(k) * 0.1, &mut points);
    }
    for i in 0..=16 {
        for k in 0..=12 {
            points.push(([14.6 + f64::from(i) * 0.05, 10.0, 2.0 + f64::from(k) * 0.05], 1));
        }
    }
    for k in 1..=20 {
        ring(28.0, 10.0, 0.15, f64::from(k) * 0.1, &mut points);
    }
    // A crown as a scanner sees one: a point every quarter metre or so.
    for i in 0..=24 {
        for j in 0..48 {
            let (u, v) = (f64::from(i) * std::f64::consts::PI / 24.0, f64::from(j) * std::f64::consts::TAU / 48.0);
            points.push(([28.0 + 2.0 * u.sin() * v.cos(), 10.0 + 2.0 * u.sin() * v.sin(), 4.0 + 2.0 * u.cos()], 5));
        }
    }
    // A tall tree whose crown starts high: by its thirds alone it looks like a sign.
    for k in 1..=40 {
        ring(35.5, 10.0, 0.15, f64::from(k) * 0.1, &mut points);
    }
    for i in 0..=24 {
        for j in 0..48 {
            let (u, v) = (f64::from(i) * std::f64::consts::PI / 24.0, f64::from(j) * std::f64::consts::TAU / 48.0);
            points.push(([35.5 + 2.0 * u.sin() * v.cos(), 10.0 + 2.0 * u.sin() * v.sin(), 6.0 + 2.0 * u.cos()], 5));
        }
    }
    let mut src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn inventory(built: &Built) -> Outcome {
    let job: Job = serde_json::from_value(json!({ "kind": "inventory", "name": "Main St", "polygon": [[0.0, 0.0], [40.0, 0.0], [40.0, 20.0], [0.0, 20.0]], "above": 0.3 })).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap()
}

#[test]
fn a_pole_a_sign_and_a_tree_are_told_apart() {
    let o = inventory(&street());
    let mut found: Vec<(String, f64, f64, f64)> = o.boxes.iter().map(|b| (b.kind.clone(), b.center[0], b.height, b.width)).collect();
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    let kinds: Vec<&str> = found.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(kinds, ["pole", "sign", "tree", "tree"], "{found:?}");
    assert!((found[0].2 - 8.0).abs() < 0.01 && found[0].3 < 0.3, "pole: {:?}", found[0]);
    assert!((found[1].2 - 2.6).abs() < 0.01 && (found[1].3 - 0.8).abs() < 0.02, "sign: {:?}", found[1]);
    assert!((found[2].2 - 6.0).abs() < 0.01 && (found[2].3 - 4.0).abs() < 0.05, "tree: {:?}", found[2]);
    assert!(o.message.starts_with("Main St: 1 pole, 1 sign, 2 trees"), "{}", o.message);
}

#[test]
fn found_things_are_drawn_with_their_labels() {
    let built = street();
    let mut s = Session::new();
    let scene = s.scene_open("street.las", built.tree.clone());
    assert!(s.run("analysis.inventory", &json!({ "scene": scene })).unwrap_err().contains("polygon"));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "z", "name": "Main St", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [40.0, 20.0, 0.0], [0.0, 20.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "z" })).unwrap();
    s.run("analysis.inventory", &json!({ "scene": scene, "above": 0.3 })).unwrap();
    let queued = s.take_analyses();
    let o = run(&serde_json::from_str(&queued[0].2).unwrap(), &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    s.analysis_done(queued[0].0, &serde_json::to_string(&o).unwrap()).unwrap();
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let objects = project["objects"].as_array().unwrap();
    for label in ["pole", "sign", "tree"] {
        let o = objects.iter().find(|o| o["label"] == label).unwrap_or_else(|| panic!("a {label}: {objects:?}"));
        assert_eq!(o["shape"]["kind"], "cuboid");
        assert!(o["attrs"]["height"].as_f64().unwrap() > 2.0);
        assert!(o["attrs"]["width"].as_f64().unwrap() > 0.1);
    }
}
