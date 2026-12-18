//! Settlement and heave at marked places: both surfaces read at every
//! Point mark, with the largest of each.

use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn site(s: &mut Session) -> u32 {
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 10.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    s.scene_open("site.las", built.tree)
}

/// A DTM result of 20 by 20 m whose height is `z(x, y)`.
fn epoch(s: &mut Session, scene: u32, z: impl Fn(f64, f64) -> f64) {
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 1.0).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, z(x, y) as f32);
        }
    }
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
}

fn marks(s: &mut Session, places: &[(&str, [f64; 3])]) {
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["measures"] = places.iter().map(|(name, p)| json!({ "kind": "point", "name": name, "points": [p] })).collect();
    s.project_load(&v.to_string(), false).unwrap();
}

fn last(s: &Session) -> Value {
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    all["results"].as_array().and_then(|r| r.last().cloned()).unwrap()
}

#[test]
fn change_at_marks_is_read_from_both_grids() {
    let mut s = Session::new();
    let scene = site(&mut s);
    epoch(&mut s, scene, |_, _| 10.0);
    // Again later: the west settled 2 cm (3 cm in its north), the east heaved 1 cm (1.5 cm in its north).
    epoch(&mut s, scene, |x, y| match (x < 10.0, y < 10.0) {
        (true, true) => 9.98,
        (true, false) => 9.97,
        (false, true) => 10.01,
        (false, false) => 10.015,
    });
    marks(&mut s, &[("P1", [4.5, 4.5, 10.0]), ("P2", [15.5, 4.5, 10.0]), ("P3", [15.5, 12.5, 10.0]), ("P4", [4.5, 14.5, 10.0])]);
    s.run("analysis.change", &json!({ "a": { "result": 1 }, "b": { "result": 2 } })).unwrap();
    let r = last(&s);
    assert_eq!(r["title"], "Change at marks");
    let rows = r["tables"][0]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0], json!(["P1", "4.500", "4.500", "10.000", "9.980", "-0.020"]));
    assert_eq!(rows[1][5], "+0.010");
    let message = r["message"].as_str().unwrap();
    assert!(message.starts_with("Change at 4 marks"), "{message}");
    assert!(message.contains("largest settlement 0.030 m at P4"), "{message}");
    assert!(message.contains("largest heave 0.015 m at P3"), "{message}");
}

#[test]
fn marks_off_either_grid_are_said() {
    let mut s = Session::new();
    let scene = site(&mut s);
    epoch(&mut s, scene, |_, _| 10.0);
    epoch(&mut s, scene, |_, _| 9.99);
    assert!(s.run("analysis.change", &json!({ "a": { "result": 1 }, "b": { "result": 2 } })).unwrap_err().contains("Point tool"));
    marks(&mut s, &[("In", [5.5, 5.5, 10.0]), ("Out", [40.0, 5.0, 10.0])]);
    s.run("analysis.change", &json!({ "a": { "result": 1 }, "b": { "result": 2 } })).unwrap();
    let r = last(&s);
    let rows = r["tables"][0]["rows"].as_array().unwrap();
    assert_eq!(rows[1][5], "off a surface");
    assert_eq!(rows[1][3], "");
    let message = r["message"].as_str().unwrap();
    assert!(message.contains("1 mark off a surface"), "{message}");
    // Not taken as zero: the one mark on both settled.
    assert!(message.contains("largest settlement 0.010 m at In"), "{message}");
    assert!(message.contains("no heave"), "{message}");
}
