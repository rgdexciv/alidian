//! Deviation from a reference: signed distances, a plane fitted inside a
//! polygon, points off a grid, and the Deviation colour mode.

use alidian_core::analysis::inspect::Reference;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, Outcome};
use alidian_core::color::Mode;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn build(points: &[[f64; 3]]) -> Built {
    octree::build(&mut MemSource::new(points.to_vec()), &BuildOpts::default(), &mut |_| {}).unwrap()
}

/// 100 by 100 points over 10 by 10 m, at heights `z(x, y)`.
fn floor(z: impl Fn(f64, f64) -> f64) -> Vec<[f64; 3]> {
    (0..10_000)
        .map(|i| {
            let (x, y) = (f64::from(i % 100) * 0.1 + 0.05, f64::from(i / 100) * 0.1 + 0.05);
            [x, y, z(x, y)]
        })
        .collect()
}

fn deviation(points: &[[f64; 3]], job: Value) -> Result<Outcome, String> {
    let built = build(points);
    let job: Job = serde_json::from_value(job).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})
}

fn row(o: &Outcome, name: &str) -> String {
    let table = o.tables.first().expect("a table");
    table.rows.iter().find(|r| r[0] == name).map(|r| r[1].clone()).unwrap_or_else(|| panic!("no row {name}: {:?}", table.rows))
}

fn number(text: &str) -> f64 {
    text.trim_end_matches(" m").trim_start_matches('+').parse().unwrap_or_else(|_| panic!("not a number: {text}"))
}

#[test]
fn deviation_from_a_level_and_a_plane_is_signed() {
    let level = Reference::Level { z: 10.0 };
    assert_eq!(level.distance([3.0, 4.0, 10.25]), Some(0.25));
    assert_eq!(level.distance([3.0, 4.0, 9.5]), Some(-0.5));
    // A wall facing east (its normal need not be of unit length): east of it is positive.
    let wall = Reference::Plane { at: [5.0, 0.0, 0.0], normal: [2.0, 0.0, 0.0] };
    assert!((wall.distance([5.5, 3.0, 1.0]).unwrap() - 0.5).abs() < 1e-12);
    assert!((wall.distance([4.0, 3.0, 1.0]).unwrap() + 1.0).abs() < 1e-12);
    assert_eq!(Reference::Plane { at: [0.0; 3], normal: [0.0; 3] }.distance([1.0; 3]), None, "no direction, no distance");
    // A floor at 10 m, a quarter of it 3 cm high.
    let o = deviation(&floor(|x, y| if x < 5.0 && y < 5.0 { 10.03 } else { 10.0 }), json!({ "kind": "deviation", "against": { "kind": "level", "z": 10.0 }, "tolerance": 0.02 })).unwrap();
    assert!(o.message.starts_with("Deviation of 10000 points from the level 10.000 m"), "{}", o.message);
    assert_eq!(row(&o, "Within ±0.020 m"), "7500 (75.0%)");
    assert!((number(&row(&o, "Highest")) - 0.03).abs() < 1e-6);
    assert!((number(&row(&o, "Lowest"))).abs() < 1e-6);
    assert!((number(&row(&o, "Mean")) - 0.0075).abs() < 0.001);
    assert_eq!(o.reference, Some(Reference::Level { z: 10.0 }));
    // The histogram counts every point measured.
    let chart = o.charts.first().expect("a histogram");
    assert_eq!(chart.title, "Deviations");
    let counted: f64 = chart.line.chunks(2).map(|pair| pair[0][1]).sum();
    assert!((counted - 10_000.0).abs() < 0.5, "{counted}");
    assert!(chart.line.len() <= 200);
}

#[test]
fn a_plane_is_fitted_to_the_points_in_a_polygon() {
    // A floor rising 1 cm a metre east and 2 cm north, with a 1 m crate on it
    // outside the polygon the plane is fitted in.
    let tilt = |x: f64, y: f64| 5.0 + 0.01 * x + 0.02 * y;
    let crate_at = |x: f64, y: f64| (7.0..8.0).contains(&x) && (7.0..8.0).contains(&y);
    let points = floor(|x, y| tilt(x, y) + if crate_at(x, y) { 1.0 } else { 0.0 });
    let polygon = [[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 5.0]];
    let o = deviation(&points, json!({ "kind": "deviation", "against": { "kind": "fit", "polygon": polygon }, "tolerance": 0.005 })).unwrap();
    let Some(Reference::Plane { normal, .. }) = o.reference.clone() else { panic!("{:?}", o.reference) };
    let want = {
        let n: [f64; 3] = [-0.01, -0.02, 1.0];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        n.map(|v| v / len)
    };
    for k in 0..3 {
        assert!((normal[k] - want[k]).abs() < 1e-6, "{normal:?} against {want:?}");
    }
    assert!(o.message.contains("plane fitted to 2500 points"), "{}", o.message);
    // Only the crate stands off the floor: a metre, measured square to the plane.
    assert_eq!(row(&o, "Within ±0.005 m"), "9900 (99.0%)");
    assert!((number(&row(&o, "Highest")) - 1.0 / (1.0 + 0.0001 + 0.0004f64).sqrt()).abs() < 1e-3);
}

#[test]
fn points_off_a_grid_have_no_value() {
    // A grid over the western half only, 10 cm under the floor.
    let mut g = Grid::new([0.0, 0.0], [5.0, 10.0], 0.5).unwrap();
    g.values.iter_mut().for_each(|v| *v = 0.9);
    let o = deviation(&floor(|_, _| 1.0), json!({ "kind": "deviation", "against": { "kind": "grid", "result": 1, "grid": 0 }, "tolerance": 0.05, "surface": g })).unwrap();
    assert_eq!(row(&o, "Off the reference"), "5000");
    assert_eq!(row(&o, "Measured"), "5000");
    assert!((number(&row(&o, "Mean")) - 0.1).abs() < 1e-4);
    assert!(o.message.contains("5000 off the reference"), "{}", o.message);
    // A grid reference with no grid sent along is refused, not taken as zero.
    let no = deviation(&floor(|_, _| 1.0), json!({ "kind": "deviation", "against": { "kind": "grid", "result": 1, "grid": 0 }, "tolerance": 0.05 })).unwrap_err();
    assert!(no.contains("grid"), "{no}");
}

#[test]
fn a_polygon_with_too_few_points_is_refused() {
    let polygon = [[50.0, 50.0], [60.0, 50.0], [60.0, 60.0]];
    let no = deviation(&floor(|_, _| 1.0), json!({ "kind": "deviation", "against": { "kind": "fit", "polygon": polygon }, "tolerance": 0.01 })).unwrap_err();
    assert!(no.contains("polygon") && no.contains("points"), "{no}");
    // Points along a line give no plane either.
    let line: Vec<[f64; 3]> = (0..500).map(|i| [f64::from(i) * 0.01, 1.0, 0.0]).collect();
    let no = deviation(&line, json!({ "kind": "deviation", "against": { "kind": "fit", "polygon": [[0.0, 0.0], [6.0, 0.0], [6.0, 2.0], [0.0, 2.0]] }, "tolerance": 0.01 })).unwrap_err();
    assert!(no.contains("plane"), "{no}");
}

#[test]
fn the_deviation_mode_colours_by_tolerance() {
    // Quarters at the level, 1 cm above (within), 3 cm above and 5 cm below.
    let z = |x: f64, y: f64| match (x < 5.0, y < 5.0) {
        (true, true) => 10.0,
        (false, true) => 10.01,
        (true, false) => 10.03,
        (false, false) => 9.95,
    };
    let points = floor(z);
    let built = build(&points);
    let mut s = Session::new();
    let scene = s.scene_open("floor.las", built.tree.clone());
    for (node, chunk) in built.chunks.iter().enumerate() {
        s.node_load(scene, node as u32, chunk.clone());
    }
    assert!(s.run("color.mode", &json!({ "mode": "deviation" })).is_err(), "nothing measured yet");
    assert!(s.run("analysis.deviation", &json!({ "scene": scene, "level": 10.0, "tolerance": 0.0 })).is_err(), "a tolerance must be more than nothing");
    assert!(s.run("analysis.deviation", &json!({ "scene": scene, "tolerance": 0.02 })).is_err(), "a reference is needed");
    s.run("analysis.deviation", &json!({ "scene": scene, "level": 10.0, "tolerance": 0.02 })).unwrap();
    let queued = s.take_analyses();
    let job: Job = serde_json::from_str(&queued[0].2).unwrap();
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    s.analysis_done(queued[0].0, &serde_json::to_string(&o).unwrap()).unwrap();
    // Shown at once.
    assert_eq!(s.color_mode(), Mode::Deviation);
    assert_ne!(s.painted_rev(), 0);
    let origin = built.tree.origin;
    let mut seen = [false; 4];
    for (node, chunk) in built.chunks.iter().enumerate() {
        let key = (scene << 24) | node as u32;
        let own = vec![[1, 2, 3, 255]; chunk.len()];
        let rgba = s.painted_rgba(key, &own).expect("coloured by deviation");
        assert_eq!(rgba.len(), chunk.len());
        for (p, c) in chunk.pos.iter().zip(&rgba) {
            let height = origin[2] + f64::from(p[2]);
            let [r, g, b, _] = c.map(i32::from);
            if (height - 10.0).abs() < 0.001 {
                assert!((r - b).abs() < 12 && (r - g).abs() < 12, "level: grey {c:?}");
                seen[0] = true;
            } else if (height - 10.01).abs() < 0.001 {
                assert!(r > b && r - b < 90, "within: a pale red {c:?}");
                seen[1] = true;
            } else if (height - 10.03).abs() < 0.001 {
                assert!(r > b + 120, "above: red {c:?}");
                seen[2] = true;
            } else {
                assert!(b > r + 120, "below: blue {c:?}");
                seen[3] = true;
            }
        }
    }
    assert_eq!(seen, [true; 4]);
    // Another mode: the parts go back to their own colours.
    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    assert_eq!(s.painted_rev(), 0);
    assert!(s.painted_rgba(scene << 24, &[[1, 2, 3, 255]]).is_none());
    // The deviation removed: its mode is no longer offered.
    s.run("color.mode", &json!({ "mode": "deviation" })).unwrap();
    let id = serde_json::from_str::<Value>(&s.snapshot("analysis")).unwrap()["results"][0]["id"].as_u64().unwrap();
    s.run("analysis.remove", &json!({ "result": id })).unwrap();
    assert_ne!(s.color_mode(), Mode::Deviation);
}

#[test]
fn noise_is_left_out_of_the_figures() {
    let mut points = floor(|_, _| 2.0);
    let mut classes = vec![2u8; points.len()];
    // Fifty stray returns, 30 m up, marked as noise.
    for i in 0..50 {
        points.push([f64::from(i) * 0.1, 5.0, 32.0]);
        classes.push(7);
    }
    let built = octree::build(&mut MemSource::new(points).with_class(classes), &BuildOpts::default(), &mut |_| {}).unwrap();
    let job: Job = serde_json::from_value(json!({ "kind": "deviation", "against": { "kind": "level", "z": 2.0 }, "tolerance": 0.01 })).unwrap();
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    assert!(o.message.contains("50 noise points left out"), "{}", o.message);
    assert_eq!(row(&o, "Measured"), "10000");
    assert!(number(&row(&o, "Highest")).abs() < 1e-6);
}
