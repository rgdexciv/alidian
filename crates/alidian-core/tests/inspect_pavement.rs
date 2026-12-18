//! Pavement (cross-fall each side, ruts under a 1.8 m straightedge, and a
//! roughness figure along the line) and a tunnel's overbreak.

use alidian_core::analysis::pavement::pavement;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// A road 40 m long along y = 4, 8 m wide, in 5 cm cells: `z(along, offset)`,
/// offset positive to the right looking east.
fn road(z: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [40.0, 8.0], 0.05).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, z(x, 4.0 - y) as f32);
        }
    }
    g
}

const LINE: [[f64; 3]; 2] = [[2.0, 4.0, 0.0], [38.0, 4.0, 0.0]];

#[test]
fn a_crowned_road_has_its_cross_slope() {
    let g = road(|_, o| 10.0 - 0.025 * o.abs());
    let p = pavement(&g, &LINE, 6.0, 7.0).unwrap();
    assert_eq!(p.stations.len(), 7);
    for s in &p.stations {
        assert!((s.fall_left.unwrap() - 2.5).abs() < 0.05, "{s:?}");
        assert!((s.fall_right.unwrap() - 2.5).abs() < 0.05, "{s:?}");
        assert!(s.rut_left.unwrap() < 0.001 && s.rut_right.unwrap() < 0.001, "{s:?}");
    }
    // Superelevated, falling 3% to the left: the right side rises outward.
    let g = road(|_, o| 10.0 + 0.03 * o);
    let s = &pavement(&g, &LINE, 6.0, 7.0).unwrap().stations[3];
    assert!((s.fall_left.unwrap() - 3.0).abs() < 0.05 && (s.fall_right.unwrap() + 3.0).abs() < 0.05, "{s:?}");
}

#[test]
fn a_rut_is_measured_under_the_straightedge() {
    // A rut 15 mm deep and 0.8 m wide in the right wheel path, 1 m right of the line.
    let g = road(|_, o| {
        let d = o - 1.0;
        10.0 - if d.abs() < 0.4 { 0.015 * (std::f64::consts::PI * d / 0.8).cos().powi(2) } else { 0.0 }
    });
    let p = pavement(&g, &LINE, 6.0, 7.0).unwrap();
    for s in &p.stations {
        assert!((s.rut_right.unwrap() - 0.015).abs() < 0.001, "{s:?}");
        assert!(s.rut_left.unwrap() < 0.0005, "{s:?}");
    }
    assert!((p.deepest.unwrap().1 - 0.015).abs() < 0.001);
}

#[test]
fn roughness_grows_with_waves_along_the_road() {
    let flat = pavement(&road(|_, _| 10.0), &LINE, 6.0, 7.0).unwrap();
    assert!(flat.roughness.unwrap() < 0.05, "{:?}", flat.roughness);
    // Waves 5 mm high and 4 m long: the slope changes by 2.15 mm a metre (RMS) over 0.25 m steps.
    let wavy = pavement(&road(|x, _| 10.0 + 0.005 * (std::f64::consts::TAU * x / 4.0).sin()), &LINE, 6.0, 7.0).unwrap();
    assert!((wavy.roughness.unwrap() - 2.15).abs() < 0.2, "{:?}", wavy.roughness);
    // A line shorter than a station gap still gives its one station; one off the grid says so.
    assert_eq!(pavement(&road(|_, _| 10.0), &[[5.0, 4.0, 0.0], [7.0, 4.0, 0.0]], 6.0, 7.0).unwrap().stations.len(), 2);
    assert!(pavement(&road(|_, _| 10.0), &[[100.0, 4.0, 0.0], [120.0, 4.0, 0.0]], 6.0, 7.0).unwrap_err().contains("grid"));
}

#[test]
fn the_pavement_result_has_a_table_and_names_its_grid() {
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20) * 0.4, 10.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("road.las", built.tree);
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dsm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "A DSM.".into(), grids: vec![NamedGrid { name: "DSM".into(), grid: road(|_, o| 10.0 - 0.025 * o.abs()) }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "r", "name": "Main St", "shape": { "kind": "polyline", "points": LINE } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "r" })).unwrap();
    s.run("analysis.pavement", &json!({ "result": 1, "every": 6.0, "width": 7.0 })).unwrap();
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let r = all["results"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(r["title"], "Pavement");
    assert!(r["message"].as_str().unwrap().starts_with("Pavement along Main St: 7 stations"), "{}", r["message"]);
    assert!(r["message"].as_str().unwrap().ends_with("From DSM of road.las (result 1), in 0.05 m cells."), "{}", r["message"]);
    assert_eq!(r["tables"][0]["rows"].as_array().unwrap().len(), 7);
}

/// A tunnel along x at 5 m: its crown dug to 3.2 m from the axis for 15 m,
/// then left at 2.8 m; its invert at the design radius, 3 m.
fn tunnel() -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for i in 0..=200 {
        let x = f64::from(i) * 0.1;
        for k in 0..180 {
            let a = f64::from(k * 2).to_radians();
            let r = if a.sin() > 0.0 { if x < 15.0 { 3.2 } else { 2.8 } } else { 3.0 };
            out.push([x, r * a.cos(), 5.0 + r * a.sin()]);
        }
    }
    out
}

#[test]
fn a_tunnel_dug_too_wide_has_overbreak() {
    let built = octree::build(&mut MemSource::new(tunnel()), &BuildOpts::default(), &mut |_| {}).unwrap();
    let job: Job = serde_json::from_value(json!({ "kind": "overbreak", "name": "Drive A", "line": [[0.0, 0.0, 5.0], [20.0, 0.0, 5.0]], "radius": 3.0, "every": 5.0, "slab": 0.5 })).unwrap();
    let o = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    let rows = &o.tables[0].rows;
    assert_eq!(rows.len(), 5, "{rows:?}");
    let num = |r: &Vec<String>, k: usize| r[k].parse::<f64>().unwrap_or_else(|_| panic!("{r:?}"));
    // Columns: station, points, most over, most under, area over, area under.
    let first = &rows[0];
    assert!((num(first, 2) - 0.2).abs() < 0.005 && num(first, 3).abs() < 0.005, "{first:?}");
    assert!((num(first, 4) - 0.62 * std::f64::consts::PI).abs() < 0.06, "half a ring of 3.2 over 3.0: {first:?}");
    let last = &rows[4];
    assert!((num(last, 3) - 0.2).abs() < 0.005 && num(last, 2).abs() < 0.005, "{last:?}");
    assert!((num(last, 5) - 0.58 * std::f64::consts::PI).abs() < 0.06, "{last:?}");
    assert!(o.message.starts_with("Drive A: overbreak up to 0.200 m, underbreak up to 0.200 m over 5 sections"), "{}", o.message);
}
