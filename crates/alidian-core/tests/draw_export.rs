use alidian_core::draw::export::{dxf, geojson};
use alidian_core::draw::geom::cuboid_corners;
use alidian_core::draw::{Object, ObjectId, Shape};
use glam::DVec3;
use serde_json::{json, Value};

fn object(id: &str, shape: Shape) -> Object {
    Object::new(ObjectId(id.into()), format!("{id} name"), shape, None)
}

fn sample() -> Vec<Object> {
    vec![
        object("kerb", Shape::Polyline { points: vec![[512_000.1234, 4_180_000.5678, 101.25], [512_010.0, 4_180_000.0, 101.5]] }),
        object("lot", Shape::Polygon { points: vec![[0.0, 0.0, 1.0], [4.0, 0.0, 1.0], [4.0, 3.0, 1.0]] }),
        object("car", Shape::Cuboid { center: [10.0, 20.0, 1.0], size: [4.0, 2.0, 1.5], yaw: std::f64::consts::FRAC_PI_2 }),
    ]
}

#[test]
fn geojson_writes_every_shape_with_full_precision() {
    let text = geojson(&sample());
    assert!(text.contains("512000.1234") && text.contains("4180000.5678"), "survey precision survives");
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["type"], "FeatureCollection");
    let features = v["features"].as_array().unwrap();
    assert_eq!(features.len(), 3);
    assert_eq!(features[0]["geometry"]["type"], "LineString");
    assert_eq!(features[0]["properties"]["name"], "kerb name");
    assert_eq!(features[0]["id"], "kerb");
    assert_eq!(features[1]["geometry"]["type"], "Polygon");
    let ring = features[1]["geometry"]["coordinates"][0].as_array().unwrap();
    assert_eq!(ring.len(), 4, "a ring ends where it starts");
    assert_eq!(ring[0], ring[3]);
    assert_eq!(features[2]["geometry"]["type"], "Polygon", "a box as its footprint");
    assert_eq!(features[2]["properties"]["height"], 1.5);
    assert_eq!(features[2]["properties"]["kind"], "box");
    assert_eq!(features[2]["geometry"]["coordinates"][0][0][2], 0.25, "the footprint lies at the box's bottom");
}

#[test]
fn dxf_has_a_polyline_per_object_and_closes_polygons() {
    let text = dxf(&sample());
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.first(), Some(&"0"));
    assert_eq!(lines.last(), Some(&"EOF"));
    assert_eq!(text.matches("\nPOLYLINE\n").count(), 2);
    assert_eq!(text.matches("\nLINE\n").count(), 12, "a box as its twelve edges");
    assert!(text.contains("512000.1234"));
    // The polygon's flags: 3D (8) and closed (1).
    let at = lines.iter().position(|l| *l == "POLYGONS").unwrap();
    let flags = lines[at..].windows(2).find(|w| w[0] == "70").map(|w| w[1]).unwrap();
    assert_eq!(flags.trim(), "9");
    assert_eq!(text.matches("\nVERTEX\n").count(), 5);
}

#[test]
fn box_corners_follow_the_heading() {
    let c = cuboid_corners(DVec3::new(10.0, 20.0, 1.0), DVec3::new(4.0, 2.0, 1.5), std::f64::consts::FRAC_PI_2);
    // Heading north: the length runs along y.
    let (xs, ys): (Vec<f64>, Vec<f64>) = c.iter().map(|p| (p.x, p.y)).unzip();
    let span = |v: &[f64]| v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min);
    assert!((span(&ys) - 4.0).abs() < 1e-9 && (span(&xs) - 2.0).abs() < 1e-9);
    assert!(c[..4].iter().all(|p| (p.z - 0.25).abs() < 1e-12) && c[4..].iter().all(|p| (p.z - 1.75).abs() < 1e-12));
}

// --- the project file ----------------------------------------------------------

mod draw_common;
use draw_common::*;

/// A session with a line, a polygon, a box and a distance measured.
fn worked() -> alidian_core::session::Session {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    key(&mut s, "o");
    for p in [at(2.0, 8.0, 0.0), at(9.0, 8.0, 0.0), at(9.0, 14.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    key(&mut s, "b");
    for p in [at(12.0, 10.0, 0.0), at(16.0, 10.0, 0.0), at(16.0, 13.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "d");
    click(&mut s, at(1.0, 18.0, 0.0));
    click(&mut s, at(7.0, 18.0, 0.0));
    s
}

fn measures(s: &alidian_core::session::Session) -> Vec<Value> {
    let m: Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    m["items"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_project_round_trips_and_keeps_unknown_fields() {
    let a = worked();
    let mut file: Value = serde_json::from_str(&a.project_json()).unwrap();
    assert_eq!((file["alidian"].as_str(), file["version"].as_u64()), (Some("project"), Some(1)));
    // A later version's field, this version does not know.
    file["annotations"] = json!({ "labels": [1, 2, 3] });

    let mut b = open();
    b.project_load(&file.to_string(), true).unwrap();
    let strip = |objects: Vec<Value>| objects.into_iter().map(|mut o| {
        o.as_object_mut().unwrap().remove("frame");
        o
    }).collect::<Vec<_>>();
    assert_eq!(strip(objects(&b)), strip(objects(&a)));
    assert_eq!(measures(&b).len(), 1);
    assert_eq!(measures(&b)[0]["name"], measures(&a)[0]["name"]);
    assert_eq!(steps(&b), ["Open project"]);

    let again: Value = serde_json::from_str(&b.project_json()).unwrap();
    assert_eq!(again["annotations"], json!({ "labels": [1, 2, 3] }));
    assert_eq!(again["history"], json!(["Draw line", "Draw polygon", "Draw box", "Open project"]));

    // Opening is one step: undo brings back what was there before.
    ctrl(&mut b, "z");
    assert!(objects(&b).is_empty());
}

#[test]
fn a_restored_project_starts_with_an_empty_history() {
    let a = worked();
    let mut b = open();
    b.project_load(&a.project_json(), false).unwrap();
    assert_eq!(objects(&b).len(), 3);
    assert!(steps(&b).is_empty());
}

#[test]
fn a_damaged_project_is_refused_without_touching_the_drawing() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    let before = (objects(&s), steps(&s));
    let line = |id: &str, name: &str| json!({ "id": id, "name": name, "shape": { "kind": "polyline", "points": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]] } });
    let project = |objects: Value| json!({ "alidian": "project", "version": 1, "objects": objects }).to_string();
    let damaged = [
        ("not JSON", "{ this is not".to_string()),
        ("not a project", json!({ "type": "FeatureCollection", "features": [] }).to_string()),
        ("a polygon of two corners", project(json!([{ "id": "p", "name": "Plot 7", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]] } }]))),
        ("a box with no size", project(json!([{ "id": "c", "name": "Crate", "shape": { "kind": "cuboid", "center": [0.0, 0.0, 0.0], "size": [1.0, 0.0, 1.0], "yaw": 0.0 } }]))),
        ("two objects with one id", project(json!([line("same", "One"), line("same", "Two")]))),
        ("an object that is not one", project(json!([{ "name": 3 }]))),
        ("a number too large", project(json!([line("big", "Big")])).replace("1.0,0.0,0.0]", "1e999,0.0,0.0]")),
    ];
    for (what, text) in damaged {
        let refusal = s.project_load(&text, true).expect_err(what);
        assert!(!refusal.is_empty(), "{what}");
        assert_eq!((objects(&s), steps(&s)), before, "{what} changed the drawing");
    }
    let named = s.project_load(&damaged_polygon(), true).unwrap_err();
    assert!(named.contains("Plot 7"), "{named}");
}

fn damaged_polygon() -> String {
    json!({ "alidian": "project", "version": 1, "objects": [{ "id": "p", "name": "Plot 7", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]] } }] }).to_string()
}

#[test]
fn the_files_panel_saves_the_drawing_and_the_project() {
    let mut s = open();
    let p = panel(&s, "files");
    for label in ["Save as GeoJSON", "Save as DXF", "Save project", "Open project"] {
        assert!(widget(&p, label).is_some(), "{label}");
    }
    assert_eq!(widget(&p, "Save as GeoJSON").unwrap()["disabled"], true, "nothing drawn yet");
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    let p = panel(&s, "files");
    assert_eq!(widget(&p, "Save as GeoJSON").unwrap()["what"], "save-geojson");
    assert_eq!(widget(&p, "Save as DXF").unwrap()["disabled"], false);
}

#[test]
fn a_project_keeps_every_digit_of_its_coordinates() {
    // Numbers whose shortest writing is long: they must come back bit for bit.
    let corners: [[f64; 3]; 3] = [[50.215999603271484, 4649000.987654321, 0.30000000000000004], [512000.12345678901, -0.1, 1e-7], [6378137.123456789, 3.141592653589793, 2.718281828459045]];
    let file = json!({ "alidian": "project", "version": 1, "objects": [{ "id": "a-1", "name": "Line 1", "shape": { "kind": "polyline", "points": corners } }] }).to_string();
    let mut s = open();
    s.project_load(&file, false).unwrap();
    let got = s.drawing().objects.iter().next().unwrap().shape.points().to_vec();
    for (g, want) in got.iter().zip(corners) {
        for k in 0..3 {
            assert_eq!(g[k].to_bits(), want[k].to_bits(), "{} came back as {}", want[k], g[k]);
        }
    }
    // And through a second save and open.
    let mut t = open();
    t.project_load(&s.project_json(), false).unwrap();
    assert_eq!(t.drawing().objects.iter().next().unwrap().shape.points(), &corners[..]);
}
