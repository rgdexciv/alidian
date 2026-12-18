//! What needs clicks can be done by giving coordinates: a measurement from
//! its points, a drawing from its corners, and the view framing a place.

mod draw_common;

use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

fn measures(s: &Session) -> Vec<Value> {
    serde_json::from_str::<Value>(&s.snapshot("measure")).unwrap()["items"].as_array().unwrap().clone()
}

fn first_value(s: &Session, id: u64) -> String {
    let m = measures(s).into_iter().find(|m| m["id"] == id).expect("the measurement is listed");
    m["values"][0]["text"].as_str().unwrap().to_string()
}

#[test]
fn a_measurement_is_added_from_points() {
    let mut s = open();
    let made = s.run("measure.add", &json!({ "kind": "distance", "points": [at(0.0, 0.0, 0.0), at(3.0, 4.0, 0.0)] })).unwrap();
    let id = made["id"].as_u64().expect("its number comes back");
    assert_eq!(first_value(&s, id), "5.000 m");
    assert_eq!(measures(&s)[0]["name"], "Distance 1");
    // Every kind, with as many points as it takes.
    let cases = [
        ("point", vec![at(1.0, 1.0, 0.0)]),
        ("path", vec![at(0.0, 0.0, 0.0), at(3.0, 0.0, 0.0), at(3.0, 4.0, 0.0)]),
        ("area", vec![at(0.0, 0.0, 0.0), at(4.0, 0.0, 0.0), at(4.0, 4.0, 0.0)]),
        ("height", vec![at(0.0, 0.0, 0.0), at(1.0, 0.0, 2.5)]),
        ("angle", vec![at(1.0, 0.0, 0.0), at(0.0, 0.0, 0.0), at(0.0, 1.0, 0.0)]),
        ("slope", vec![at(0.0, 0.0, 0.0), at(10.0, 0.0, 1.0)]),
    ];
    for (kind, points) in cases {
        let made = s.run("measure.add", &json!({ "kind": kind, "points": points, "name": format!("My {kind}") })).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let id = made["id"].as_u64().unwrap();
        let m = measures(&s).into_iter().find(|m| m["id"] == id).unwrap();
        assert_eq!(m["kind"], kind);
        assert_eq!(m["name"], format!("My {kind}"));
    }
    let by = |name: &str| measures(&s).into_iter().find(|m| m["name"] == name).unwrap()["values"][0]["text"].as_str().unwrap().to_string();
    assert_eq!(by("My path"), "7.000 m");
    assert_eq!(by("My area"), "8.00 m²");
    assert_eq!(by("My angle"), "90.00°");
    assert_eq!(by("My slope"), "10.00 %");
}

#[test]
fn a_measurement_needs_the_right_points() {
    let mut s = open();
    let why = s.run("measure.add", &json!({ "kind": "area", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] })).unwrap_err();
    assert!(why.contains("three"), "the kind's own words: {why}");
    let why = s.run("measure.add", &json!({ "kind": "distance", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0), at(2.0, 0.0, 0.0)] })).unwrap_err();
    assert!(why.contains("2 points"), "{why}");
    let why = s.run("measure.add", &json!({ "kind": "volume", "points": [at(0.0, 0.0, 0.0)] })).unwrap_err();
    assert!(why.contains("point, distance, path, area, height, angle or slope"), "{why}");
    assert!(s.run("measure.add", &json!({ "kind": "point", "points": [[1.0, "x", 3.0]] })).is_err());
    assert!(s.run("measure.add", &json!({ "kind": "point", "points": [[1.0, 2.0]] })).is_err());
    assert!(s.run("measure.add", &json!({ "kind": "point", "points": [] })).is_err());
    let many: Vec<[f64; 3]> = (0..10_001).map(|i| at(f64::from(i) * 0.001, 0.0, 0.0)).collect();
    assert!(s.run("measure.add", &json!({ "kind": "path", "points": many })).unwrap_err().contains("10000"));
    assert!(measures(&s).is_empty(), "nothing refused was added");
}

fn object(s: &Session, id: &str) -> Value {
    objects(s).into_iter().find(|o| o["id"] == id).unwrap_or_else(|| panic!("object {id} is drawn"))
}

#[test]
fn a_drawing_is_added_from_coordinates() {
    let mut s = open();
    let line = s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(1.0, 1.0, 0.0), at(5.0, 1.0, 0.0)] } })).unwrap();
    let line = line["id"].as_str().unwrap().to_string();
    assert_eq!(object(&s, &line)["name"], "Line 1");
    assert_eq!(steps(&s).last().unwrap(), "Draw line");

    let poly = s.run("draw.add", &json!({ "shape": { "kind": "polygon", "points": [at(0.0, 0.0, 0.0), at(4.0, 0.0, 0.0), at(4.0, 3.0, 0.0)] }, "name": "Pad" })).unwrap();
    let poly = poly["id"].as_str().unwrap().to_string();
    assert_eq!(object(&s, &poly)["name"], "Pad");

    // A box by its middle, size and heading in degrees, labelled by name.
    let boxed = s.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": at(10.0, 10.0, 1.0), "size": [4.0, 2.0, 1.5], "yaw": 90.0 }, "label": "Car" })).unwrap();
    let boxed = boxed["id"].as_str().unwrap().to_string();
    let b = object(&s, &boxed);
    assert_eq!(b["label"], "car");
    assert_eq!(b["name"], "Car 1");
    assert!((b["shape"]["yaw"].as_f64().unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert_eq!(b["shape"]["size"], json!([4.0, 2.0, 1.5]));
    // A label given by its id works too.
    let truck = s.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": at(15.0, 10.0, 1.0), "size": [8.0, 2.5, 3.0] }, "label": "truck" })).unwrap();
    assert_eq!(object(&s, truck["id"].as_str().unwrap())["label"], "truck");

    // An arc through three points and a curve through four become lines.
    let arc = s.run("draw.add", &json!({ "shape": { "kind": "arc", "points": [at(0.0, 0.0, 0.0), at(1.0, 1.0, 0.0), at(2.0, 0.0, 0.0)] } })).unwrap();
    let arc = object(&s, arc["id"].as_str().unwrap());
    assert_eq!(arc["shape"]["kind"], "polyline");
    assert!(arc["shape"]["points"].as_array().unwrap().len() > 3);
    let curve = s.run("draw.add", &json!({ "shape": { "kind": "spline", "points": [at(0.0, 0.0, 0.0), at(1.0, 2.0, 0.0), at(2.0, 0.0, 0.0), at(3.0, 2.0, 0.0)] } })).unwrap();
    assert!(object(&s, curve["id"].as_str().unwrap())["shape"]["points"].as_array().unwrap().len() > 4);

    // Each add is one step of the history, undone by undo.
    let before = objects(&s).len();
    s.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(objects(&s).len(), before - 1);
}

#[test]
fn a_bad_drawing_is_refused_and_adds_nothing() {
    let mut s = open();
    let cases = [
        (json!({ "shape": { "kind": "polygon", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] } }), "three"),
        (json!({ "shape": { "kind": "polyline", "points": [at(0.0, 0.0, 0.0)] } }), "two"),
        (json!({ "shape": { "kind": "cuboid", "center": at(0.0, 0.0, 0.0), "size": [1.0, 0.0, 1.0] } }), "size"),
        (json!({ "shape": { "kind": "cuboid", "center": [1.0, 2.0], "size": [1.0, 1.0, 1.0] } }), "center"),
        (json!({ "shape": { "kind": "arc", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] } }), "three"),
        (json!({ "shape": { "kind": "circle", "points": [] } }), "polyline, polygon, arc, spline or cuboid"),
        (json!({ "shape": { "kind": "cuboid", "center": at(0.0, 0.0, 0.0), "size": [1.0, 1.0, 1.0] }, "label": "Lane line" }), "line label"),
        (json!({ "shape": { "kind": "polyline", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] }, "label": "Spaceship" }), "no label"),
        (json!({ "shape": "polyline" }), "shape"),
    ];
    for (args, words) in cases {
        let why = s.run("draw.add", &args).expect_err(&format!("{args} is refused"));
        assert!(why.contains(words), "{args}: {why}");
    }
    assert!(objects(&s).is_empty());
}

#[test]
fn adds_work_with_any_tool_in_hand_and_leave_it_alone() {
    let mut s = open();
    s.run("draw.polygon", &Value::Null).unwrap();
    click(&mut s, at(1.0, 1.0, 0.0));
    s.run("measure.add", &json!({ "kind": "distance", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] })).unwrap();
    s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] } })).unwrap();
    assert_eq!(draw(&s)["tool"], "Polygon", "the tool stays in hand");
    assert_eq!(draw(&s)["draft"], 1, "with its placed corner");
    // And a click-made measurement is still made the same way.
    s.run("measure.distance", &Value::Null).unwrap();
    click(&mut s, at(2.0, 2.0, 0.0));
    click(&mut s, at(5.0, 6.0, 0.0));
    assert_eq!(measures(&s).len(), 2);
}

#[test]
fn the_view_frames_a_place() {
    let mut s = open();
    let (lo, hi) = (at(14.0, 14.0, 0.0), at(18.0, 17.0, 0.0));
    s.run("view.frame", &json!({ "min": lo, "max": hi })).unwrap();
    s.update(W / H, H);
    for corner in [lo, hi, [lo[0], hi[1], 0.0 + lo[2]], [hi[0], lo[1], lo[2]]] {
        let (x, y) = on_screen(&s, corner);
        assert!((0.0..=W).contains(&x) && (0.0..=H).contains(&y), "{corner:?} is in view at {x}, {y}");
    }
    let (cx, cy) = on_screen(&s, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]]);
    assert!((cx - W / 2.0).abs() < W * 0.1 && (cy - H / 2.0).abs() < H * 0.1, "the middle is near the middle: {cx}, {cy}");
    // Smaller than the whole cloud: the place fills more of the view than the cloud did.
    let (ax, _) = on_screen(&s, lo);
    let (bx, _) = on_screen(&s, hi);
    assert!((bx - ax).abs() > W * 0.3, "the place is large in view");

    s.run("view.frame", &json!({ "center": at(5.0, 5.0, 0.0), "radius": 2.0 })).unwrap();
    s.update(W / H, H);
    let (x, y) = on_screen(&s, at(5.0, 5.0, 0.0));
    assert!((x - W / 2.0).abs() < 2.0 && (y - H / 2.0).abs() < 2.0, "{x}, {y}");

    for bad in [json!({ "min": lo, "max": lo }), json!({ "center": at(0.0, 0.0, 0.0), "radius": 0.0 }), json!({ "min": lo }), json!({ "center": at(0.0, 0.0, 0.0) }), json!({}), json!({ "min": [f64::MAX, 0.0, 0.0], "max": hi })] {
        assert!(s.run("view.frame", &bad).is_err(), "{bad} is refused");
    }
}

#[test]
fn huge_shapes_are_refused_before_heavy_work() {
    let mut s = open();
    let ring = |n: usize| -> Vec<[f64; 3]> { (0..n).map(|i| { let t = i as f64 / n as f64 * std::f64::consts::TAU; at(10.0 + 8.0 * t.cos(), 10.0 + 8.0 * t.sin(), 0.0) }).collect() };
    // Corners past the cap are refused before the crossing check (which grows with their square).
    let why = s.run("draw.add", &json!({ "shape": { "kind": "polygon", "points": ring(2_001) } })).unwrap_err();
    assert!(why.contains("2000"), "{why}");
    assert!(s.run("draw.add", &json!({ "shape": { "kind": "polygon", "points": ring(2_000) } })).is_ok());
    let line: Vec<[f64; 3]> = (0..10_001).map(|i| at(i as f64 * 0.01, 0.0, 0.0)).collect();
    assert!(s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": line } })).unwrap_err().contains("10000"));
    // A curve that swings up and down as well as across.
    let wavy = |n: usize| -> Vec<[f64; 3]> { (0..n).map(|i| at(i as f64 * 1000.0, if i % 2 == 0 { 0.0 } else { 1000.0 }, if i % 3 == 0 { 0.0 } else { 500.0 })).collect() };
    assert!(s.run("draw.add", &json!({ "shape": { "kind": "spline", "points": wavy(501) } })).unwrap_err().contains("500"));
    // A curve fine enough to need too many points is refused by what it would make.
    s.run("draw.tolerance", &json!({ "m": 0.001 })).unwrap();
    let why = s.run("draw.add", &json!({ "shape": { "kind": "spline", "points": wavy(400) } })).unwrap_err();
    assert!(why.contains("50000"), "{why}");
    for o in objects(&s) {
        let n = o["shape"]["points"].as_array().map_or(0, Vec::len);
        assert!(n <= 50_000, "{n} points kept");
    }
}
