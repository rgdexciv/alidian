//! What the Inspection review found: a DSM taken as the ground, a floor in a
//! column's box, points with no ground or past a cap left out unsaid, wires
//! left out of clearance unsaid, F-numbers below the scan's noise, ceilings
//! in a floor's fit, ruts on coarse cells, figures kept after a move, and an
//! unbounded road.

use alidian_core::analysis::pavement::pavement;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};
use std::time::Instant;

fn build(points: &[([f64; 3], u8)]) -> Built {
    let mut src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn job(built: &Built, job: Value) -> Result<Outcome, String> {
    let job: Job = serde_json::from_value(job).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})
}

fn flat(lo: [f64; 2], hi: [f64; 2], cell: f64, z: f32) -> Grid {
    let mut g = Grid::new(lo, hi, cell).unwrap();
    g.values.iter_mut().for_each(|v| *v = z);
    g
}

fn grid_result(s: &mut Session, scene: u32, kind: &str, name: &str, grid: Grid) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": kind } })).unwrap();
    let id = s.take_analyses()[0].0;
    let o = Outcome { message: format!("A {name}."), grids: vec![NamedGrid { name: name.into(), grid }], ..Outcome::default() };
    s.analysis_done(id, &serde_json::to_string(&o).unwrap()).unwrap();
}

fn panel(s: &Session, id: &str) -> Value {
    let all: Value = serde_json::from_str(&s.snapshot("panels")).unwrap();
    all.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["widgets"].clone()
}

fn button(v: &Value, label: &str) -> Option<Value> {
    match v {
        Value::Object(m) if m.get("w").and_then(Value::as_str) == Some("button") && m.get("label").and_then(Value::as_str) == Some(label) => m.get("run").cloned(),
        Value::Object(m) => m.values().find_map(|x| button(x, label)),
        Value::Array(a) => a.iter().find_map(|x| button(x, label)),
        _ => None,
    }
}

fn row(o: &Outcome, name: &str) -> String {
    o.tables[0].rows.iter().find(|r| r[0] == name).map(|r| r[1].clone()).unwrap_or_else(|| panic!("no row {name}: {:?}", o.tables[0].rows))
}

fn lead(text: &str) -> f64 {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).find(|w| !w.is_empty()).and_then(|w| w.parse().ok()).unwrap_or_else(|| panic!("no number in {text}"))
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn normal(&mut self) -> f64 {
        (0..12).map(|_| self.next()).sum::<f64>() - 6.0
    }
}

/// Ground every half metre over 30 by 10 m, two trees 6 m tall at x = 5 and x = 20.
fn zone_site() -> Vec<([f64; 3], u8)> {
    let mut out = Vec::new();
    for i in 0..60 {
        for j in 0..20 {
            out.push(([f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0], 2));
        }
    }
    for x in [5.0, 20.0] {
        for k in 1..=60 {
            for (dx, dy) in [(0.0, 0.0), (0.4, 0.4), (-0.4, 0.4), (0.4, -0.4), (-0.4, -0.4)] {
                out.push(([x + dx, 5.0 + dy, f64::from(k) * 0.1], 5));
            }
        }
    }
    out
}

const ZONE: [[f64; 2]; 4] = [[0.0, 0.0], [30.0, 0.0], [30.0, 10.0], [0.0, 10.0]];

#[test]
fn the_ground_is_a_dtm_and_is_named() {
    let built = build(&zone_site());
    let mut s = Session::new();
    let a = s.scene_open("a.las", built.tree.clone());
    grid_result(&mut s, a, "dtm", "DTM", flat([-1.0, -1.0], [31.0, 11.0], 1.0, 0.0));
    grid_result(&mut s, a, "dsm", "DSM", flat([-1.0, -1.0], [31.0, 11.0], 1.0, 6.0));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "z", "name": "Corridor", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [30.0, 10.0, 0.0], [0.0, 10.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "z" })).unwrap();
    s.run("survey.block", &json!({ "block": "inspection" })).unwrap();
    // The newer DSM is not the ground: the DTM is.
    assert_eq!(button(&panel(&s, "survey"), "Find encroachments").unwrap()["args"]["ground"], json!({ "result": 1, "grid": 0 }));
    let no = s.run("analysis.encroachment", &json!({ "scene": a, "above": 3.0, "ground": { "result": 2 } })).unwrap_err();
    assert!(no.contains("DTM"), "{no}");
    s.run("analysis.encroachment", &json!({ "scene": a, "above": 3.0, "ground": { "result": 1 } })).unwrap();
    let queued = s.take_analyses();
    let o = run(&serde_json::from_str(&queued[0].2).unwrap(), &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    assert!(o.message.contains("above DTM of a.las (result 1)"), "{}", o.message);
}

/// A plumb column 0.4 m square at (10, 20), 3 m tall from a floor at 5 m.
fn column_on_a_floor() -> Vec<([f64; 3], u8)> {
    let mut out = Vec::new();
    for k in 0..150 {
        let h = f64::from(k) * 0.02;
        for i in 0..20 {
            let t = f64::from(i) * 0.02 - 0.2;
            for p in [[10.0 + t, 19.8, 5.0 + h], [10.0 + t, 20.2, 5.0 + h], [9.8, 20.0 + t, 5.0 + h], [10.2, 20.0 + t, 5.0 + h]] {
                out.push((p, 1));
            }
        }
    }
    for i in 0..60 {
        for j in 0..60 {
            out.push(([8.5 + f64::from(i) * 0.05, 18.5 + f64::from(j) * 0.05, 5.0], 1));
        }
    }
    out
}

#[test]
fn a_floor_in_the_box_does_not_lean_the_column() {
    // A box drawn a little off the column's middle, down to the floor.
    let o = job(&build(&column_on_a_floor()), json!({ "kind": "verticality", "name": "Pier", "center": [10.1, 20.0, 6.45], "size": [1.2, 1.2, 3.1], "yaw": 0.0 })).unwrap();
    assert!(lead(&row(&o, "Tilt")) < 0.05, "{}: {}", row(&o, "Tilt"), o.message);
    assert!(o.message.contains("left out"), "the floor's slice is said: {}", o.message);
}

#[test]
fn points_without_ground_are_counted() {
    let built = build(&zone_site());
    // A DTM over the west half only: the tree at x = 20 has no ground under it.
    let o = job(&built, json!({ "kind": "encroachment", "name": "Corridor", "polygon": ZONE, "above": 3.0, "ground": flat([-1.0, -1.0], [15.0, 11.0], 1.0, 0.0), "ground_label": "DTM West" })).unwrap();
    assert_eq!(o.boxes.len(), 1);
    assert!(o.message.contains("had no ground under them"), "{}", o.message);
    // A zone off the cloud: said, not an all-clear.
    let away = [[100.0, 100.0], [110.0, 100.0], [110.0, 110.0], [100.0, 110.0]];
    let no = job(&built, json!({ "kind": "encroachment", "name": "Away", "polygon": away, "above": 3.0 })).unwrap_err();
    assert!(no.contains("No point of the cloud lies in Away"), "{no}");
}

/// Ground, a wire classed as conductor along y = 0 at 10 m, and a tree under it.
fn line_site() -> Vec<([f64; 3], u8)> {
    let mut out = Vec::new();
    for i in 0..100 {
        for j in 0..20 {
            out.push(([f64::from(i) * 0.5, f64::from(j) * 0.5 - 5.0, 0.0], 2));
        }
    }
    for i in 0..500 {
        out.push(([f64::from(i) * 0.1, 0.0, 10.0], 14));
    }
    for k in 0..=85 {
        out.push(([20.0, 0.0, f64::from(k) * 0.1], 5));
    }
    out
}

#[test]
fn clearance_says_what_it_left_out() {
    let built = build(&line_site());
    // A boom path 3 m beside the conductor.
    let path = json!([[0.0, 3.0, 10.0], [50.0, 3.0, 10.0]]);
    let o = job(&built, json!({ "kind": "clearance", "name": "Boom path", "line": path, "reach": 3.2 })).unwrap();
    assert!(o.message.contains("500 wire and tower points within 3.2 m were left out"), "{}", o.message);
    let o = job(&built, json!({ "kind": "clearance", "name": "Boom path", "line": path, "reach": 3.2, "wires": true })).unwrap();
    assert!(o.message.starts_with("Boom path: the nearest point is 3.00 m away"), "{}", o.message);
}

#[test]
fn caps_are_said() {
    let built = build(&line_site());
    let long: Vec<[f64; 3]> = (0..2501).map(|i| [f64::from(i) * 0.02, 0.0, 9.0]).collect();
    let no = job(&built, json!({ "kind": "clearance", "name": "Long", "line": long, "reach": 2.0 })).unwrap_err();
    assert!(no.contains("2000 corners"), "{no}");
    let no = job(&built, json!({ "kind": "overbreak", "name": "Long", "line": long, "radius": 3.0, "every": 5.0, "slab": 0.5 })).unwrap_err();
    assert!(no.contains("2000 corners"), "{no}");
    // 600 things standing in a zone: the 500 with most points are drawn, and that is said.
    let mut points: Vec<([f64; 3], u8)> = Vec::new();
    for i in 0..60 {
        for j in 0..40 {
            points.push(([f64::from(i), f64::from(j), 0.0], 2));
        }
    }
    for k in 0..600 {
        let (x, y) = (1.0 + f64::from(k % 30) * 2.0, 1.0 + f64::from(k / 30) * 2.0);
        for h in 0..6 {
            points.push(([x, y, 4.0 + f64::from(h) * 0.05], 1));
        }
    }
    let o = job(&build(&points), json!({ "kind": "encroachment", "name": "Yard", "polygon": [[0.0, 0.0], [60.0, 0.0], [60.0, 40.0], [0.0, 40.0]], "above": 3.0 })).unwrap();
    assert_eq!(o.boxes.len(), 500);
    assert!(o.message.contains("600 found"), "{}", o.message);
}

/// A dead-flat floor of 10 by 10 m, a point every 2 cm, scanned with noise.
fn noisy_floor(sigma: f64) -> Vec<([f64; 3], u8)> {
    let mut rng = Rng(9);
    (0..250_000).map(|i| ([f64::from(i % 500) * 0.02 + 0.01, f64::from(i / 500) * 0.02 + 0.01, 3.0 + sigma * rng.normal()], 1)).collect()
}

fn flatness(built: &Built) -> Outcome {
    job(built, json!({ "kind": "flatness", "name": "Slab", "polygon": [[0.5, 0.5], [9.5, 0.5], [9.5, 9.5], [0.5, 9.5]] })).unwrap()
}

#[test]
fn a_noisy_floor_says_its_noise_floor() {
    let o = flatness(&build(&noisy_floor(0.002)));
    let floor = lead(&row(&o, "FF the scan can show"));
    assert!((22.0..38.0).contains(&floor), "{floor}");
    assert!(o.message.contains("near what the scan's noise allows"), "{}", o.message);
}

#[test]
fn a_ceiling_over_the_floor_is_left_out() {
    let mut points: Vec<([f64; 3], u8)> = (0..62_500).map(|i| ([f64::from(i % 250) * 0.04 + 0.02, f64::from(i / 250) * 0.04 + 0.02, 3.0], 1)).collect();
    points.extend((0..62_500).map(|i| ([f64::from(i % 250) * 0.04 + 0.02, f64::from(i / 250) * 0.04 + 0.02, 6.0], 1)));
    let o = flatness(&build(&points));
    assert_eq!(row(&o, "FF"), "999+", "{}", o.message);
    assert!(lead(&row(&o, "Range")) < 0.5, "{}", row(&o, "Range"));
    assert!(o.message.contains("above the floor left out"), "{}", o.message);
}

#[test]
fn ruts_need_a_fine_surface() {
    let mut g = Grid::new([0.0, 0.0], [40.0, 8.0], 1.0).unwrap();
    g.values.iter_mut().for_each(|v| *v = 10.0);
    let p = pavement(&g, &[[2.0, 4.0, 0.0], [38.0, 4.0, 0.0]], 6.0, 7.0).unwrap();
    assert!(p.stations.iter().all(|s| s.rut_left.is_none() && s.rut_right.is_none()));
    assert!(p.note.contains("ruts need a surface of 10 cm cells or finer"), "{}", p.note);
}

#[test]
fn an_unbounded_road_is_bounded() {
    let g = flat([0.0, 0.0], [40.0, 8.0], 0.05, 10.0);
    let t = Instant::now();
    let _ = pavement(&g, &[[0.0, 4.0, 0.0], [2e9, 4.0, 0.0]], 2e9, 7.0);
    assert!(t.elapsed().as_secs_f64() < 5.0, "took {:.1} s", t.elapsed().as_secs_f64());
    // The longest road its stations allow (1,999 km, 2,000 stations): read in at most 200,000 steps.
    let p = pavement(&g, &[[0.0, 4.0, 0.0], [1.999e6, 4.0, 0.0]], 1000.0, 7.0).unwrap();
    assert!(p.along >= 9.99, "{}", p.along);
    let p = pavement(&g, &[[2.0, 4.0, 0.0], [38.0, 4.0, 0.0]], 6.0, 7.0).unwrap();
    assert!((p.along - 0.25).abs() < 1e-12);
}

#[test]
fn a_moved_cloud_marks_its_deviations_stale() {
    let built = build(&zone_site());
    let mut s = Session::new();
    let a = s.scene_open("a.las", built.tree.clone());
    let b = s.scene_open("b.las", built.tree.clone());
    s.run("analysis.deviation", &json!({ "scene": a, "level": 0.0, "tolerance": 0.02 })).unwrap();
    let id = s.take_analyses()[0].0;
    let o = Outcome { message: "Deviation of 2000 points.".into(), reference: Some(alidian_core::analysis::inspect::Reference::Level { z: 0.0 }), ..Outcome::default() };
    s.analysis_done(id, &serde_json::to_string(&o).unwrap()).unwrap();
    // a is registered onto b and moved.
    s.run("analysis.register", &json!({ "moving": a, "fixed": b })).unwrap();
    let sample = s.take_analyses()[0].0;
    s.analysis_done(sample, &serde_json::to_string(&Outcome { points: vec![[0.0, 0.0, 0.0]; 20], ..Outcome::default() }).unwrap()).unwrap();
    let fit = s.take_analyses()[0].0;
    let shift = glam::DMat4::from_translation(glam::DVec3::new(0.0, 0.0, 0.5)).to_cols_array();
    s.analysis_done(fit, &serde_json::to_string(&Outcome { message: "Fitted.".into(), transform: Some(shift), ..Outcome::default() }).unwrap()).unwrap();
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let fitted = all["results"].as_array().unwrap().last().unwrap()["id"].clone();
    s.run("analysis.apply", &json!({ "result": fitted })).unwrap();
    let mv = s.take_analyses()[0].0;
    s.analysis_done_with(mv, &serde_json::to_string(&Outcome { message: "Moved.".into(), ..Outcome::default() }).unwrap(), Some(built.tree.clone())).unwrap();
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let deviation = all["results"].as_array().unwrap().iter().find(|r| r["title"] == "Deviation").unwrap().clone();
    assert_eq!(deviation["stale"], true);
    s.run("layout.show_results", &Value::Null).ok();
    let mut said = Vec::new();
    fn texts(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                if let Some(t) = m.get("text").and_then(Value::as_str) {
                    out.push(t.to_string());
                }
                m.values().for_each(|x| texts(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
            _ => {}
        }
    }
    texts(&panel(&s, "results"), &mut said);
    assert!(said.iter().any(|t| t.contains("measure again")), "{said:?}");
}
