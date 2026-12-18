//! Flatness: a floor's plane, its points' deviations from it, and its
//! F-numbers (ASTM E1155) along sample lines.

use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// A floor of 10 by 10 m, a point every 2 cm, at heights `z(x, y)`.
fn floor(z: impl Fn(f64, f64) -> f64) -> Vec<[f64; 3]> {
    (0..250_000)
        .map(|i| {
            let (x, y) = (f64::from(i % 500) * 0.02 + 0.01, f64::from(i / 500) * 0.02 + 0.01);
            [x, y, z(x, y)]
        })
        .collect()
}

fn flatness(points: &[[f64; 3]]) -> Result<Outcome, String> {
    let built = octree::build(&mut MemSource::new(points.to_vec()), &BuildOpts::default(), &mut |_| {}).unwrap();
    let job: Job = serde_json::from_value(json!({ "kind": "flatness", "name": "Slab A", "polygon": [[0.5, 0.5], [9.5, 0.5], [9.5, 9.5], [0.5, 9.5]] })).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})
}

fn row(o: &Outcome, name: &str) -> String {
    o.tables[0].rows.iter().find(|r| r[0] == name).map(|r| r[1].clone()).unwrap_or_else(|| panic!("no row {name}: {:?}", o.tables[0].rows))
}

fn lead(text: &str) -> f64 {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).find(|w| !w.is_empty()).and_then(|w| w.parse().ok()).unwrap_or_else(|| panic!("no number in {text}"))
}

#[test]
fn a_perfect_floor_is_flat_and_level() {
    let o = flatness(&floor(|_, _| 3.0)).unwrap();
    assert!(o.message.starts_with("Slab A: FF 999+, FL 999+"), "{}", o.message);
    assert_eq!(row(&o, "FF"), "999+");
    assert_eq!(row(&o, "FL"), "999+");
    assert!(lead(&row(&o, "Range")) < 0.01, "{}", row(&o, "Range"));
    // Sample lines 3 m apart both ways across 9 m: three each way.
    assert_eq!(row(&o, "Sample lines"), "6");
}

#[test]
fn a_tilted_wavy_floor_has_lower_numbers() {
    // Falling 1 in 200 to the east and to the north: flat, but not level.
    let tilted = flatness(&floor(|x, y| 3.0 - 0.005 * x - 0.005 * y)).unwrap();
    assert_eq!(row(&tilted, "FF"), "999+");
    // Ten feet at 1 in 200 is 0.6 in, along every line: FL = 12.5 / 0.6.
    assert!((lead(&row(&tilted, "FL")) - 20.8).abs() < 0.5, "{}", row(&tilted, "FL"));
    assert!(lead(&row(&tilted, "Plane from level")) > 0.25, "{}", row(&tilted, "Plane from level"));
    // Waves of 3 mm, 2 m long, running east: the lines along them see them.
    let wavy = flatness(&floor(|x, _| 3.0 + 0.003 * (std::f64::consts::TAU * x / 2.0).sin())).unwrap();
    // Lines along the waves read about 21; lines across them see none. E1155
    // pools them by readings: 21 x root 2, about 30.
    let ff = lead(&row(&wavy, "FF"));
    assert!((25.0..36.0).contains(&ff), "{ff}");
    assert!(lead(&row(&wavy, "Range")) > 5.5, "{}", row(&wavy, "Range"));
}

#[test]
fn the_selected_polygon_is_measured() {
    let mut s = Session::new();
    let built = octree::build(&mut MemSource::new(floor(|_, _| 3.0)), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("slab.las", built.tree);
    assert!(s.run("analysis.flatness", &json!({ "scene": scene })).unwrap_err().contains("polygon"));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "p", "name": "Bay 3", "shape": { "kind": "polygon", "points": [[1.0, 1.0, 3.0], [4.0, 1.0, 3.0], [4.0, 4.0, 3.0], [1.0, 4.0, 3.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "p" })).unwrap();
    s.run("analysis.flatness", &json!({ "scene": scene })).unwrap();
    let job: Value = serde_json::from_str(&s.take_analyses()[0].2).unwrap();
    assert_eq!(job["kind"], "flatness");
    assert_eq!(job["name"], "Bay 3");
    assert_eq!(job["polygon"][2], json!([4.0, 4.0]));
}

#[test]
fn lines_combine_as_the_standards_worked_example() {
    // E1155: 100 readings at FF 24.5 and 80 at FF 40 make 28.8 from 180.
    let f = alidian_core::analysis::inspect::composite(&[(100, 24.5), (80, 40.0)]);
    assert!((f - 28.8).abs() < 0.05, "{f}");
    assert!(alidian_core::analysis::inspect::composite(&[(10, f64::INFINITY)]).is_infinite());
    assert!(alidian_core::analysis::inspect::composite(&[]).is_nan());
}
