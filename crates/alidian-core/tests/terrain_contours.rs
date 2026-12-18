//! Contours: marching squares over a grid, chained into lines and rings,
//! simplified, bounded, and made into labelled lines in one step.

use alidian_core::analysis::contour::contours;
use alidian_core::analysis::Grid;

fn grid(cols: usize, rows: usize, cell: f64, value: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [cols as f64 * cell, rows as f64 * cell], cell).unwrap();
    for r in 0..rows {
        for c in 0..cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, value(x, y) as f32);
        }
    }
    g
}

#[test]
fn contours_of_a_cone_are_closed_circles() {
    let cone = grid(80, 80, 0.5, |x, y| 10.0 - ((x - 20.0).powi(2) + (y - 20.0).powi(2)).sqrt());
    let lines = contours(&cone, 1.0, 5.0).unwrap();
    let five: Vec<_> = lines.iter().filter(|l| (l.z - 5.0).abs() < 1e-9).collect();
    assert_eq!(five.len(), 1, "one line at 5 m");
    let ring = five[0];
    assert!(ring.closed && ring.major);
    assert_eq!(ring.points.first(), ring.points.last());
    for p in &ring.points {
        let r = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
        assert!((r - 5.0).abs() < 0.1, "{r} m from the middle");
        assert_eq!(p[2], 5.0);
    }
    assert!(ring.points.len() >= 12, "round enough");
    assert!(!lines.iter().find(|l| (l.z - 4.0).abs() < 1e-9).unwrap().major);
}

#[test]
fn a_plane_gives_one_straight_line_each_interval() {
    let ramp = grid(40, 20, 0.5, |x, _| 0.2 * x);
    let lines = contours(&ramp, 1.0, 5.0).unwrap();
    // Heights from 0.05 to 3.95: levels 1, 2 and 3.
    assert_eq!(lines.iter().map(|l| l.z).collect::<Vec<_>>(), vec![1.0, 2.0, 3.0]);
    for l in &lines {
        assert!(!l.closed);
        assert_eq!(l.points.len(), 2, "straight, so two points are enough");
        assert!(l.points.iter().all(|p| (p[0] - l.z / 0.2).abs() < 1e-6));
    }
}

#[test]
fn holes_split_contours_and_too_many_are_refused() {
    let mut ramp = grid(40, 20, 0.5, |x, _| 0.2 * x);
    // A hole across the middle, from south to north... except one row: the line breaks.
    for r in 5..15 {
        ramp.set(9, r, f32::NAN);
    }
    let at = contours(&ramp, 1.0, 5.0).unwrap();
    assert_eq!(at.iter().filter(|l| (l.z - 1.0).abs() < 1e-9).count(), 2, "the hole splits the 1 m line");
    let rough = grid(400, 400, 0.5, |x, y| ((x * 7.3).sin() + (y * 5.1).cos()) * 50.0);
    let no = contours(&rough, 0.001, 0.005).unwrap_err();
    assert!(no.contains("interval"), "{no}");
    assert!(contours(&ramp, 0.0, 5.0).is_err());
}

#[test]
fn contours_and_breaklines_become_labelled_lines_in_one_step_each() {
    use alidian_core::analysis::{NamedGrid, Outcome};
    use alidian_core::io::MemSource;
    use alidian_core::octree::{self, BuildOpts};
    use alidian_core::session::Session;
    use serde_json::{json, Value};
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    // A ridge: four contour levels a side and one breakline along its top.
    let ridge = grid(40, 30, 0.5, |x, _| 5.0 - 0.5 * (x - 10.0).abs());
    let outcome = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: ridge }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    let objects = |s: &Session| -> Vec<Value> { serde_json::from_str::<Value>(&s.snapshot("draw")).unwrap()["objects"].as_array().cloned().unwrap_or_default() };
    s.run("analysis.contours", &json!({ "result": 1, "minor": 1.0, "major": 2.0 })).unwrap();
    let made = objects(&s);
    assert!(made.iter().all(|o| o["label"] == "contour" || o["label"] == "contour_major"));
    assert!(made.iter().any(|o| o["label"] == "contour_major"), "every 2 m line is major");
    let labels: Value = serde_json::from_str(&s.snapshot("labels")).unwrap();
    assert!(labels.to_string().contains("Major contour"), "the labels are added to the list");
    let four = made.iter().filter(|o| o["attrs"]["elevation"] == 4.0).count();
    assert_eq!(four, 2, "one 4 m line each side of the ridge");
    s.run("edit.undo", &Value::Null).unwrap();
    assert!(objects(&s).is_empty(), "one step");
    s.run("analysis.breaklines", &json!({ "result": 1, "degrees": 20.0 })).unwrap();
    let lines = objects(&s);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["label"], "slope_break", "traced, not drawn");
    assert!(s.run("analysis.contours", &json!({ "result": 9 })).is_err());
}
