//! What the Extraction review found: spans and stacked wires fitted as one,
//! line layouts with no wire found, fits drawn without a check, touching
//! things boxed together, lamp posts called trees, sawtooth curbs, curb caps
//! unsaid, curbs on coarse cells, sparse roofs, ground called a roof, and
//! hull areas.

use alidian_core::analysis::extract::{curbs, FoundShape};
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use serde_json::json;

fn build(points: &[([f64; 3], u8)]) -> Built {
    let mut src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn job(points: &[([f64; 3], u8)], spec: serde_json::Value) -> Outcome {
    let built = build(points);
    let job: Job = serde_json::from_value(spec).unwrap();
    run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap()
}

fn ground(out: &mut Vec<([f64; 3], u8)>, x: [f64; 2], y: [f64; 2]) {
    let mut i = x[0];
    while i < x[1] {
        let mut j = y[0];
        while j < y[1] {
            out.push(([i, j, 0.0], 2));
            j += 1.0;
        }
        i += 1.0;
    }
}

fn pole(out: &mut Vec<([f64; 3], u8)>, x: f64, y: f64, top: f64) {
    let mut z = 0.1;
    while z <= top {
        for a in 0..6 {
            let t = f64::from(a) * std::f64::consts::TAU / 6.0;
            out.push(([x + 0.15 * t.cos(), y + 0.15 * t.sin(), z], 1));
        }
        z += 0.1;
    }
}

/// A wire hung between two points at the same height, as a catenary of
/// parameter `k`, a point every 10 cm.
fn wire(out: &mut Vec<([f64; 3], u8)>, from: [f64; 3], to: [f64; 3], k: f64) {
    let span = (to[0] - from[0]).hypot(to[1] - from[1]);
    let n = (span / 0.1) as i32;
    let low = from[2] - k * ((span / 2.0 / k).cosh() - 1.0);
    for i in 0..=n {
        let t = f64::from(i) / f64::from(n);
        let s = t * span;
        out.push(([from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, low + k * (((s - span / 2.0) / k).cosh() - 1.0)], 1));
    }
}

fn wires(points: &[([f64; 3], u8)], zone: [[f64; 2]; 4]) -> Outcome {
    job(points, json!({ "kind": "wires", "name": "Line", "polygon": zone, "above": 3.0 }))
}

fn value(s: &FoundShape, key: &str) -> f64 {
    s.values.iter().find(|(k, _)| k == key).map(|(_, v)| *v).unwrap_or_else(|| panic!("no {key}: {:?}", s.values))
}

const STREET: [[f64; 2]; 4] = [[-5.0, -5.0], [95.0, -5.0], [95.0, 25.0], [-5.0, 25.0]];

/// The parameter of a catenary hanging `sag` over `span`.
fn parameter(span: f64, sag: f64) -> f64 {
    let (mut lo, mut hi) = (1.0f64, 1e6f64);
    for _ in 0..200 {
        let k = (lo * hi).sqrt();
        if k * ((span / 2.0 / k).cosh() - 1.0) > sag {
            lo = k;
        } else {
            hi = k;
        }
    }
    (lo * hi).sqrt()
}

#[test]
fn two_spans_are_fitted_apart() {
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    for x in [0.0, 40.0, 80.0] {
        pole(&mut p, x, 10.0, 10.5);
    }
    let k = parameter(40.0, 1.0);
    wire(&mut p, [0.0, 10.0, 10.0], [40.0, 10.0, 10.0], k);
    wire(&mut p, [40.0, 10.0, 10.0], [80.0, 10.0, 10.0], k);
    let o = wires(&p, STREET);
    assert_eq!(o.shapes.len(), 2, "{}", o.message);
    for w in &o.shapes {
        assert!((value(w, "span") - 40.0).abs() < 0.5, "{:?}", w.values);
        assert!((value(w, "sag") - 1.0).abs() < 0.05, "{:?}", w.values);
        assert!((value(w, "clearance") - 9.0).abs() < 0.05, "{:?}", w.values);
    }
}

#[test]
fn stacked_wires_and_crossarms_are_parted() {
    // Two wires on one plan line, hung from 12 m and 11 m.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    pole(&mut p, 0.0, 10.0, 12.5);
    pole(&mut p, 60.0, 10.0, 12.5);
    wire(&mut p, [0.0, 10.0, 12.0], [60.0, 10.0, 12.0], 200.0);
    wire(&mut p, [0.0, 10.0, 11.0], [60.0, 10.0, 11.0], 200.0);
    let o = wires(&p, STREET);
    assert_eq!(o.shapes.len(), 2, "{}", o.message);
    let lowest = o.shapes.iter().map(|w| value(w, "clearance")).fold(f64::INFINITY, f64::min);
    assert!((lowest - 8.746).abs() < 0.05, "{lowest}");
    // Two wires only 40 cm apart in height share voxels: parted by their fit.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    pole(&mut p, 0.0, 10.0, 12.5);
    pole(&mut p, 60.0, 10.0, 12.5);
    wire(&mut p, [0.0, 10.0, 12.0], [60.0, 10.0, 12.0], 200.0);
    wire(&mut p, [0.0, 10.0, 11.6], [60.0, 10.0, 11.6], 200.0);
    let o = wires(&p, STREET);
    assert_eq!(o.shapes.len(), 2, "{}", o.message);
    for w in &o.shapes {
        assert!((value(w, "sag") - 2.254).abs() < 0.05, "{:?}", w.values);
    }
    // Three phases 1.2 m apart on crossarms, and three levels 1.5 m apart.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    // Crossarms hung 60 cm in front of the poles, outside their columns.
    for (x, arm) in [(0.0, 0.6), (60.0, 59.4)] {
        pole(&mut p, x, 10.0, 12.5);
        for i in 0..=26 {
            p.push(([arm, 8.7 + f64::from(i) * 0.1, 12.0], 1));
        }
    }
    for y in [8.8, 10.0, 11.2] {
        wire(&mut p, [0.0, y, 12.0], [60.0, y, 12.0], 200.0);
    }
    assert_eq!(wires(&p, STREET).shapes.len(), 3);
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    pole(&mut p, 0.0, 10.0, 12.5);
    pole(&mut p, 60.0, 10.0, 12.5);
    for z in [12.0, 10.5, 9.0] {
        wire(&mut p, [0.0, 10.0, z], [60.0, 10.0, z], 200.0);
    }
    assert_eq!(wires(&p, STREET).shapes.len(), 3);
}

#[test]
fn a_line_turning_at_a_pole_gives_both_spans() {
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    let turn = 25f64.to_radians();
    let ends = [[0.0, 2.0, 10.0], [40.0, 2.0, 10.0], [40.0 + 40.0 * turn.cos(), 2.0 + 40.0 * turn.sin(), 10.0]];
    for e in &ends {
        pole(&mut p, e[0], e[1], 10.5);
    }
    let k = parameter(40.0, 1.0);
    wire(&mut p, ends[0], ends[1], k);
    wire(&mut p, ends[1], ends[2], k);
    assert_eq!(wires(&p, [[-5.0, -5.0], [95.0, -5.0], [95.0, 25.0], [-5.0, 25.0]]).shapes.len(), 2);
}

#[test]
fn what_does_not_hang_like_a_wire_is_left_out_or_drawn_straight() {
    // A wall 30 m long and 3.9 m high: no wire.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 45.0], [-5.0, 25.0]);
    let mut x = 0.0;
    while x <= 30.0 {
        let mut z = 3.1;
        while z <= 7.0 {
            p.push(([x, 10.0, z], 1));
            z += 0.1;
        }
        x += 0.1;
    }
    let o = wires(&p, STREET);
    assert!(o.shapes.is_empty(), "{}", o.message);
    assert!(o.message.starts_with("Line: no wire found"), "{}", o.message);
    // A cable rising 6 m to 10 m over 30 m, pulled straight: drawn straight.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 45.0], [-5.0, 25.0]);
    for i in 0..=300 {
        let t = f64::from(i) / 300.0;
        p.push(([30.0 * t, 10.0, 6.0 + 4.0 * t], 1));
    }
    let o = wires(&p, STREET);
    assert_eq!(o.shapes.len(), 1, "{}", o.message);
    assert!((value(&o.shapes[0], "clearance") - 6.0).abs() < 0.1, "{:?}", o.shapes[0].values);
    assert!(value(&o.shapes[0], "sag") < 0.05, "{:?}", o.shapes[0].values);
}

fn inventory(points: &[([f64; 3], u8)]) -> Outcome {
    job(points, json!({ "kind": "inventory", "name": "Street", "polygon": STREET, "above": 0.3 }))
}

fn kinds(o: &Outcome) -> Vec<String> {
    let mut found: Vec<(f64, String)> = o.boxes.iter().map(|b| (b.center[0], b.kind.clone())).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, k)| k).collect()
}

#[test]
fn touching_things_are_told_apart() {
    // Two poles with a wire between them: two poles.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    pole(&mut p, 10.0, 10.0, 10.5);
    pole(&mut p, 50.0, 10.0, 10.5);
    wire(&mut p, [10.0, 10.0, 10.0], [50.0, 10.0, 10.0], 300.0);
    let o = inventory(&p);
    assert_eq!(kinds(&o), ["pole", "pole"], "{}", o.message);
    assert!(o.boxes.iter().all(|b| b.width < 1.0), "{:?}", o.boxes);
    assert!(o.boxes.iter().all(|b| b.size[0] < 2.0), "the wire is not in their boxes: {:?}", o.boxes);
    // A sign under the edge of a tree's crown: a sign and a tree.
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    pole(&mut p, 30.0, 10.0, 2.0);
    for i in 0..=24 {
        for j in 0..48 {
            let (u, v) = (f64::from(i) * std::f64::consts::PI / 24.0, f64::from(j) * std::f64::consts::TAU / 48.0);
            p.push(([30.0 + 2.5 * u.sin() * v.cos(), 10.0 + 2.5 * u.sin() * v.sin(), 4.5 + 2.5 * u.cos()], 5));
        }
    }
    // The sign's panel (2.6 m to 3.3 m) reaches into the crown's lower edge.
    pole(&mut p, 32.2, 10.0, 2.6);
    for i in 0..=16 {
        for k in 0..=14 {
            p.push(([31.8 + f64::from(i) * 0.05, 10.0, 2.6 + f64::from(k) * 0.05], 1));
        }
    }
    // Parted where they stand; the crown that touches the sign goes with it,
    // so it is named Object, and that is said.
    let o = inventory(&p);
    assert_eq!(kinds(&o), ["tree", "object"], "{}", o.message);
    assert!(o.message.contains("joined to another"), "{}", o.message);
}

#[test]
fn a_lamp_post_and_a_leaning_pole_are_poles() {
    let mut p = Vec::new();
    ground(&mut p, [-5.0, 95.0], [-5.0, 25.0]);
    // A lamp post 8 m tall with an arm reaching 2 m.
    pole(&mut p, 10.0, 10.0, 8.0);
    for i in 0..=20 {
        p.push(([10.0 + f64::from(i) * 0.1, 10.0, 7.8], 1));
    }
    // A pole 8 m tall leaning 3 degrees.
    let lean = 3f64.to_radians().tan();
    let mut z = 0.1;
    while z <= 8.0 {
        for a in 0..6 {
            let t = f64::from(a) * std::f64::consts::TAU / 6.0;
            p.push(([40.0 + lean * z + 0.15 * t.cos(), 10.0 + 0.15 * t.sin(), z], 1));
        }
        z += 0.1;
    }
    assert_eq!(kinds(&inventory(&p)), ["pole", "pole"]);
}

/// Ground at 10 m in 10 cm cells, raised 15 cm on the far side of a kerb
/// running at `angle` degrees to the east through (10, 10).
fn kerb(angle: f64, cell: f64) -> Grid {
    let (s, c) = angle.to_radians().sin_cos();
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], cell).unwrap();
    for r in 0..g.rows {
        for col in 0..g.cols {
            let [x, y] = g.centre(col, r);
            let side = -(x - 10.0) * s + (y - 10.0) * c;
            g.set(col, r, if side > 0.0 { 10.15 } else { 10.0 });
        }
    }
    g
}

#[test]
fn a_kerb_across_the_cells_keeps_its_top() {
    let found = curbs(&kerb(20.0, 0.1), 0.05, 0.35).unwrap();
    let (line, _) = found.iter().max_by_key(|(l, _)| l.len()).expect("a curb");
    assert!(line.iter().all(|p| (p[2] - 10.15).abs() < 0.01), "the kerb's top all along: {:?}", line.iter().map(|p| p[2]).collect::<Vec<_>>());
    assert!(line.len() <= 12, "a straight kerb, not a staircase: {} corners", line.len());
    // On 1 m cells a ramp reads as a step: such a surface is refused.
    let no = curbs(&kerb(0.0, 1.0), 0.05, 0.35).unwrap_err();
    assert!(no.contains("25 cm"), "{no}");
}

#[test]
fn more_curbs_than_are_drawn_are_said() {
    let mut s = alidian_core::session::Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("yard.las", built.tree);
    // 576 kerbed islands, 1.2 m square, on a 2.5 m lattice.
    let mut g = Grid::new([0.0, 0.0], [60.0, 60.0], 0.1).unwrap();
    for r in 0..g.rows {
        for col in 0..g.cols {
            let [x, y] = g.centre(col, r);
            let island = (x % 2.5) > 0.6 && (x % 2.5) < 1.8 && (y % 2.5) > 0.6 && (y % 2.5) < 1.8;
            g.set(col, r, if island { 10.15 } else { 10.0 });
        }
    }
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let id = s.take_analyses()[0].0;
    let o = Outcome { message: "A DTM.".into(), grids: vec![alidian_core::analysis::NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(id, &serde_json::to_string(&o).unwrap()).unwrap();
    s.run("analysis.curbs", &json!({ "result": 1 })).unwrap();
    let all: serde_json::Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let r = all["results"].as_array().unwrap().last().unwrap().clone();
    let message = r["message"].as_str().unwrap();
    assert!(message.contains("found: the 500 longest are drawn"), "{message}");
    assert_eq!(r["tables"][0]["rows"].as_array().unwrap().len(), 500);
}

fn planes(points: &[([f64; 3], u8)], zone: [[f64; 2]; 4]) -> Outcome {
    job(points, json!({ "kind": "planes", "name": "House", "polygon": zone, "least": 50 }))
}

#[test]
fn a_sparse_roof_is_found() {
    // A flat roof 12 by 12 m at 6 m, a point every 35 cm, as from the air.
    let mut p = Vec::new();
    for i in 0..35 {
        for j in 0..35 {
            p.push(([f64::from(i) * 0.35, f64::from(j) * 0.35, 6.0], 6));
        }
    }
    let o = planes(&p, [[-1.0, -1.0], [13.0, -1.0], [13.0, 13.0], [-1.0, 13.0]]);
    assert_eq!(o.shapes.iter().filter(|s| s.kind == "roof").count(), 1, "{}", o.message);
}

#[test]
fn ground_is_not_a_roof_and_areas_are_the_points_own() {
    // A gable house on its plot: classified ground round it, four walls, two roof slopes.
    let mut p = Vec::new();
    let mut x = -6.0;
    while x <= 16.0 {
        let mut y = -6.0;
        while y <= 14.0 {
            if !(-0.1..=10.1).contains(&x) || !(-0.1..=8.1).contains(&y) {
                p.push(([x, y, 0.0], 2));
            }
            y += 0.1;
        }
        x += 0.1;
    }
    let mut i = 0.0;
    while i <= 10.0 {
        let mut z = 0.0;
        while z <= 3.0 {
            p.push(([i, 0.0, z], 6));
            p.push(([i, 8.0, z], 6));
            z += 0.1;
        }
        i += 0.1;
    }
    let mut j = 0.1;
    while j < 8.0 {
        let top = 3.0 + 2.0 * (1.0 - (j - 4.0f64).abs() / 4.0);
        let mut z = 0.0;
        while z <= top {
            p.push(([0.0, j, z], 6));
            p.push(([10.0, j, z], 6));
            z += 0.1;
        }
        j += 0.1;
    }
    let mut i = 0.0;
    while i <= 10.0 {
        let mut j = 0.0;
        while j <= 8.0 {
            p.push(([i, j, 5.0 - 2.0 * (j - 4.0f64).abs() / 4.0 + 0.0], 6));
            j += 0.1;
        }
        i += 0.1;
    }
    let o = planes(&p, [[-6.0, -6.0], [16.0, -6.0], [16.0, 14.0], [-6.0, 14.0]]);
    let count = |k: &str| o.shapes.iter().filter(|s| s.kind == k).count();
    assert_eq!((count("wall"), count("roof"), count("floor")), (4, 2, 0), "{}", o.message);
    // An L-shaped flat roof of 108 m2: its area is its points', not its hull's (125.4).
    let mut p = Vec::new();
    let mut i = 0.0;
    while i <= 12.0 {
        let mut j = 0.0;
        while j <= 12.0 {
            if i <= 6.0 || j <= 6.0 {
                p.push(([i, j, 6.0], 6));
            }
            j += 0.1;
        }
        i += 0.1;
    }
    let o = planes(&p, [[-1.0, -1.0], [13.0, -1.0], [13.0, 13.0], [-1.0, 13.0]]);
    let roof = o.shapes.iter().find(|s| s.kind == "roof").expect("a roof");
    assert!((value(roof, "area") - 108.0).abs() < 6.0, "{:?}", roof.values);
}
