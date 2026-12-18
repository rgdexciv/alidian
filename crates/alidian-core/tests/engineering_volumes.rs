//! Volumes within polygons against a level or another surface, and
//! stockpiles measured above a base fitted to their edges.

use alidian_core::analysis::volume::{stockpile, volume, Against};
use alidian_core::analysis::Grid;

fn grid(value: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 0.25).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, value(x, y) as f32);
        }
    }
    g
}

fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 3]> {
    vec![[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]]
}

#[test]
fn a_box_of_known_size_has_its_volume() {
    let g = grid(|x, y| if (5.0..9.0).contains(&x) && (5.0..10.0).contains(&y) { 2.0 } else { 0.0 });
    let v = volume(&g, &square(2.0, 2.0, 12.0, 12.0), Against::Level(0.0)).unwrap();
    assert!((v.cut - 40.0).abs() < 1e-6, "{v:?}");
    assert!(v.fill.abs() < 1e-9);
    assert!((v.area - 100.0).abs() < 1e-6);
    assert!((v.cut_area - 20.0).abs() < 1e-6);
}

#[test]
fn cut_and_fill_split_at_the_level() {
    let g = grid(|x, _| 0.1 * x);
    let v = volume(&g, &square(0.0, 0.0, 20.0, 10.0), Against::Level(1.0)).unwrap();
    assert!((v.cut - 50.0).abs() < 1e-3 && (v.fill - 50.0).abs() < 1e-3, "{v:?}");
    assert!(v.net.abs() < 1e-3);
    assert!((v.cut_area - 100.0).abs() < 1e-6 && (v.fill_area - 100.0).abs() < 1e-6);
    // Against another surface: a plane 0.5 m lower everywhere.
    let lower = grid(|x, _| 0.1 * x - 0.5);
    let w = volume(&g, &square(0.0, 0.0, 20.0, 10.0), Against::Surface(&lower)).unwrap();
    assert!((w.cut - 100.0).abs() < 1e-3 && w.fill.abs() < 1e-9, "{w:?}");
}

#[test]
fn unknown_cells_are_counted_not_zero() {
    let g = grid(|x, y| if (4.0..6.0).contains(&x) && (4.0..6.0).contains(&y) { f64::NAN } else { 1.0 });
    let v = volume(&g, &square(0.0, 0.0, 10.0, 10.0), Against::Level(0.0)).unwrap();
    assert!((v.unknown_area - 4.0).abs() < 1e-6, "{v:?}");
    assert!((v.cut - 96.0).abs() < 1e-6, "only known cells count");
    assert!(volume(&g, &square(100.0, 100.0, 110.0, 110.0), Against::Level(0.0)).unwrap_err().contains("no cell"));
    assert!(volume(&g, &[[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]], Against::Level(0.0)).is_err(), "a polygon needs three corners");
}

#[test]
fn a_pile_on_a_slope_is_measured_above_its_edge() {
    let ground = |x: f64, y: f64| 0.05 * x + 0.02 * y;
    let g = grid(|x, y| ground(x, y) + (3.0 * (1.0 - ((x - 10.0).powi(2) + (y - 10.0).powi(2)).sqrt() / 4.0)).max(0.0));
    let v = stockpile(&g, &square(4.0, 4.0, 16.0, 16.0)).unwrap();
    let cone = std::f64::consts::PI * 16.0 * 3.0 / 3.0;
    assert!((v.cut - cone).abs() / cone < 0.03, "{} against {cone}", v.cut);
    assert!(v.fill < 0.5, "the base follows the slope: {}", v.fill);
}

#[test]
fn volumes_and_stockpiles_are_results() {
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
    let g = grid(|x, y| if (5.0..9.0).contains(&x) && (5.0..10.0).contains(&y) { 2.0 } else { 0.0 });
    let outcome = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    assert!(s.run("analysis.volume", &json!({ "result": 1, "level": 0.0 })).unwrap_err().contains("Select a polygon"));
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([
        { "id": "a", "name": "Pad A", "shape": { "kind": "polygon", "points": square(2.0, 2.0, 12.0, 12.0) } },
        { "id": "b", "name": "Pad B", "shape": { "kind": "polygon", "points": square(14.0, 14.0, 18.0, 18.0) } }
    ]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "a" })).unwrap();
    s.run("draw.select", &json!({ "id": "b", "add": true })).unwrap();
    s.run("analysis.volume", &json!({ "result": 1, "level": 0.0 })).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let last = topic["results"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["title"], "Volume");
    let rows = last["tables"][0]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "each polygon and the total");
    assert_eq!(rows[0][0], "Pad A");
    assert_eq!(rows[2][0], "Total");
    s.run("analysis.stockpiles", &json!({ "result": 1 })).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert_eq!(topic["results"].as_array().unwrap().last().unwrap()["title"], "Stockpiles");
}
