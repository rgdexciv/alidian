//! Verticality: the lean of a column of points in a box, its offset top to
//! bottom, and its middle up its height.

use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// A column 0.4 m square and 3 m tall standing at (10, 20) on ground at 5 m,
/// leaning `lean` metres a metre toward the east and north: its four faces,
/// a point every 2 cm.
fn column(lean: [f64; 2]) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for k in 0..150 {
        let h = f64::from(k) * 0.02;
        let (cx, cy) = (10.0 + lean[0] * h, 20.0 + lean[1] * h);
        for i in 0..20 {
            let t = f64::from(i) * 0.02 - 0.2;
            out.extend([[cx + t, cy - 0.2, 5.0 + h], [cx + t, cy + 0.2, 5.0 + h], [cx - 0.2, cy + t, 5.0 + h], [cx + 0.2, cy + t, 5.0 + h]]);
        }
    }
    // Ground around it, which the box leaves out.
    for i in 0..400 {
        out.push([8.0 + f64::from(i % 20) * 0.2, 18.0 + f64::from(i / 20) * 0.2, 4.95]);
    }
    out
}

fn verticality(points: &[[f64; 3]], center: [f64; 3], size: [f64; 3], yaw: f64) -> Result<Outcome, String> {
    let built = octree::build(&mut MemSource::new(points.to_vec()), &BuildOpts::default(), &mut |_| {}).unwrap();
    let job: Job = serde_json::from_value(json!({ "kind": "verticality", "name": "Pier 1", "center": center, "size": size, "yaw": yaw })).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})
}

fn row(o: &Outcome, name: &str) -> String {
    o.tables[0].rows.iter().find(|r| r[0] == name).map(|r| r[1].clone()).unwrap_or_else(|| panic!("no row {name}: {:?}", o.tables[0].rows))
}

fn lead(text: &str) -> f64 {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).find(|w| !w.is_empty()).and_then(|w| w.parse().ok()).unwrap_or_else(|| panic!("no number in {text}"))
}

#[test]
fn a_leaning_column_has_its_tilt() {
    // 1 in 100 toward the east; the box turned a little, as drawn round it.
    let o = verticality(&column([0.01, 0.0]), [10.015, 20.0, 6.55], [1.2, 1.2, 3.0], 0.3).unwrap();
    assert!(o.message.starts_with("Pier 1 leans "), "{}", o.message);
    assert!((lead(&row(&o, "Tilt")) - 0.01f64.atan().to_degrees()).abs() < 0.01, "{}", row(&o, "Tilt"));
    assert!((lead(&row(&o, "Tilt as 1 in")) - 100.0).abs() < 2.0, "{}", row(&o, "Tilt as 1 in"));
    // From 5.06 m to 7.98 m: the box starts above the ground at its foot.
    assert!((lead(&row(&o, "Top off the bottom")) - 0.0292).abs() < 0.001, "{}", row(&o, "Top off the bottom"));
    assert!((lead(&row(&o, "Toward")) - 90.0).abs() < 1.0, "east: {}", row(&o, "Toward"));
    assert!((lead(&row(&o, "Height")) - 2.92).abs() < 0.01, "{}", row(&o, "Height"));
    // The middle, slice by slice, up its height.
    let chart = &o.charts[0];
    assert_eq!((chart.x.as_str(), chart.y.as_str()), ("Height", "Offset"));
    assert!(chart.line.len() >= 11, "{}", chart.line.len());
    assert!(chart.line.windows(2).all(|w| w[1][0] > w[0][0]));
    // Leaning north-east, 1 in 200 each way.
    let o = verticality(&column([0.005, 0.005]), [10.01, 20.01, 6.55], [1.2, 1.2, 3.0], 0.0).unwrap();
    assert!((lead(&row(&o, "Toward")) - 45.0).abs() < 1.0, "{}", row(&o, "Toward"));
    // Upright: no lean to speak of.
    let o = verticality(&column([0.0, 0.0]), [10.0, 20.0, 6.55], [1.2, 1.2, 3.0], 0.0).unwrap();
    assert!(lead(&row(&o, "Tilt")) < 0.001, "{}", row(&o, "Tilt"));
}

#[test]
fn a_box_with_too_few_points_is_refused() {
    let points = column([0.0, 0.0]);
    let no = verticality(&points, [30.0, 30.0, 6.0], [1.0, 1.0, 3.0], 0.0).unwrap_err();
    assert!(no.contains("points"), "{no}");
    // Points in too short a run of height: no axis to speak of.
    let no = verticality(&points, [10.0, 20.0, 5.1], [1.0, 1.0, 0.3], 0.0).unwrap_err();
    assert!(no.contains("tall"), "{no}");
}

#[test]
fn the_selected_box_is_measured() {
    let mut s = Session::new();
    let built = octree::build(&mut MemSource::new(column([0.01, 0.0])), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    assert!(s.run("analysis.verticality", &json!({ "scene": scene })).unwrap_err().contains("Select a box"));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "b", "name": "Pier 1", "shape": { "kind": "cuboid", "center": [10.0, 20.0, 6.5], "size": [1.2, 1.2, 3.1], "yaw": 0.0 } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "b" })).unwrap();
    s.run("analysis.verticality", &json!({ "scene": scene })).unwrap();
    let queued = s.take_analyses();
    let job: Value = serde_json::from_str(&queued[0].2).unwrap();
    assert_eq!(job["kind"], "verticality");
    assert_eq!(job["name"], "Pier 1");
    assert_eq!(job["center"], json!([10.0, 20.0, 6.5]));
}

#[test]
fn a_turned_box_holds_what_lies_along_it() {
    // Two upright columns, the second 1 m east and 1 m north of the first;
    // a box drawn along the line between them, turned 45° from east.
    let mut points: Vec<[f64; 3]> = column([0.0, 0.0]).into_iter().filter(|p| p[2] > 4.99).collect();
    points.extend(column([0.0, 0.0]).into_iter().filter(|p| p[2] > 4.99).map(|p| [p[0] + 1.0, p[1] + 1.0, p[2]]));
    let o = verticality(&points, [10.5, 20.5, 6.55], [2.2, 0.6, 3.0], std::f64::consts::FRAC_PI_4).unwrap();
    assert_eq!(row(&o, "Points"), "23520");
}
