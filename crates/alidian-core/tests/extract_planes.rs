//! Planes of buildings: walls, floors and roofs found by growing regions of
//! like normals, outlined on their planes, and exported as OBJ faces.

use alidian_core::analysis::extract::FoundShape;
use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::draw::{Object, ObjectId, Shape};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use serde_json::json;

/// A box building 10 by 6 m and 4 m tall at (20, 30): four walls, a floor
/// and a flat roof, a point every 10 cm.
fn building() -> Built {
    let mut p: Vec<[f64; 3]> = Vec::new();
    let (x0, y0) = (20.0, 30.0);
    for i in 0..=100 {
        for k in 0..=40 {
            let (x, z) = (x0 + f64::from(i) * 0.1, f64::from(k) * 0.1);
            p.push([x, y0, z]);
            p.push([x, y0 + 6.0, z]);
        }
    }
    for j in 1..60 {
        for k in 0..=40 {
            let (y, z) = (y0 + f64::from(j) * 0.1, f64::from(k) * 0.1);
            p.push([x0, y, z]);
            p.push([x0 + 10.0, y, z]);
        }
    }
    for i in 1..100 {
        for j in 1..60 {
            let (x, y) = (x0 + f64::from(i) * 0.1, y0 + f64::from(j) * 0.1);
            p.push([x, y, 0.0]);
            p.push([x, y, 4.0]);
        }
    }
    octree::build(&mut MemSource::new(p), &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn planes(built: &Built) -> Outcome {
    let job: Job = serde_json::from_value(json!({ "kind": "planes", "name": "Block A", "polygon": [[18.0, 28.0], [32.0, 28.0], [32.0, 38.0], [18.0, 38.0]], "least": 200 })).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap()
}

fn value(s: &FoundShape, key: &str) -> f64 {
    s.values.iter().find(|(k, _)| k == key).map(|(_, v)| *v).unwrap_or_else(|| panic!("no {key}: {:?}", s.values))
}

#[test]
fn a_box_building_gives_its_walls_floor_and_roof() {
    let o = planes(&building());
    let count = |kind: &str| o.shapes.iter().filter(|s| s.kind == kind).count();
    assert_eq!((count("wall"), count("floor"), count("roof")), (4, 1, 1), "{}", o.message);
    for s in &o.shapes {
        assert!(s.closed && s.points.len() >= 3, "{s:?}");
    }
    let roof = o.shapes.iter().find(|s| s.kind == "roof").unwrap();
    assert!(roof.points.iter().all(|p| (p[2] - 4.0).abs() < 0.05), "the roof lies at 4 m: {:?}", roof.points);
    assert!((value(roof, "area") - 60.0).abs() < 6.0, "{:?}", roof.values);
    let mut walls: Vec<f64> = o.shapes.iter().filter(|s| s.kind == "wall").map(|s| value(s, "area")).collect();
    walls.sort_by(f64::total_cmp);
    assert!((walls[0] - 24.0).abs() < 4.0 && (walls[3] - 40.0).abs() < 5.0, "{walls:?}");
    assert!(o.message.starts_with("Block A: 4 walls, 1 floor, 1 roof"), "{}", o.message);
}

#[test]
fn polygons_export_as_obj_faces() {
    let square = |z: f64| vec![[0.0, 0.0, z], [4.0, 0.0, z], [4.0, 3.0, z], [0.0, 3.0, z]];
    let mut roof = Object::new(ObjectId("r".into()), "Roof 1".into(), Shape::Polygon { points: square(4.0) }, None);
    roof.label = Some("roof".into());
    let floor = Object::new(ObjectId("f".into()), "Floor 1".into(), Shape::Polygon { points: square(0.0) }, None);
    let line = Object::new(ObjectId("l".into()), "Line".into(), Shape::Polyline { points: square(1.0) }, None);
    let obj = alidian_core::draw::export::obj(&[roof, floor, line]);
    assert!(obj.starts_with("# Alidian"), "{obj}");
    assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 8, "{obj}");
    let faces: Vec<&str> = obj.lines().filter(|l| l.starts_with("f ")).collect();
    assert_eq!(faces, ["f 1 2 3 4", "f 5 6 7 8"]);
    assert!(obj.contains("o Roof 1") && obj.contains("o Floor 1") && !obj.contains("o Line"), "{obj}");
    assert!(obj.contains("v 4.000 3.000 4.000"), "{obj}");
}
