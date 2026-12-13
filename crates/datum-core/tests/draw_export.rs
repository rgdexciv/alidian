use datum_core::draw::export::{dxf, geojson};
use datum_core::draw::geom::cuboid_corners;
use datum_core::draw::{Object, ObjectId, Shape};
use glam::DVec3;
use serde_json::Value;

fn object(id: &str, shape: Shape) -> Object {
    Object { id: ObjectId(id.into()), name: format!("{id} name"), shape, frame: None }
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
