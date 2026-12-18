//! Grids from grids: cut and fill between surfaces, slope and aspect,
//! drainage with its streams, and floods.

use alidian_core::analysis::drainage::{drainage, flood};
use alidian_core::analysis::slope::{aspect, cut_fill, slope};
use alidian_core::analysis::Grid;

fn grid_at(x0: f64, y0: f64, side: f64, cell: f64, value: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([x0, y0], [x0 + side, y0 + side], cell).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, value(x, y) as f32);
        }
    }
    g
}

fn grid(value: impl Fn(f64, f64) -> f64) -> Grid {
    grid_at(0.0, 0.0, 20.0, 0.25, value)
}

#[test]
fn cut_fill_of_two_planes_is_their_difference() {
    let a = grid(|x, _| 0.1 * x + 2.0);
    let b = grid_at(0.0, 0.0, 20.0, 0.5, |_, y| 0.05 * y);
    let d = cut_fill(&a, &b).unwrap();
    assert_eq!((d.cols, d.rows), (a.cols, a.rows));
    for (c, r) in [(10, 10), (40, 60), (70, 20)] {
        let [x, y] = d.centre(c, r);
        assert!((f64::from(d.get(c, r).unwrap()) - (0.1 * x + 2.0 - 0.05 * y)).abs() < 1e-3);
    }
}

#[test]
fn surfaces_that_do_not_overlap_are_refused() {
    let a = grid(|_, _| 1.0);
    let far = grid_at(1000.0, 1000.0, 20.0, 0.25, |_, _| 1.0);
    assert!(cut_fill(&a, &far).unwrap_err().contains("overlap"));
}

#[test]
fn the_slope_of_a_plane_is_its_angle() {
    let s = slope(&grid(|x, _| 0.5 * x));
    let want = 0.5f64.atan().to_degrees();
    for (c, r) in [(10, 10), (40, 40), (70, 5)] {
        assert!((f64::from(s.get(c, r).unwrap()) - want).abs() < 0.01);
    }
}

#[test]
fn aspect_points_downhill() {
    let north = aspect(&grid(|_, y| -0.2 * y));
    assert!(f64::from(north.get(40, 40).unwrap()).abs() < 0.01, "down to the north: 0°");
    let west = aspect(&grid(|x, _| 0.3 * x));
    assert!((f64::from(west.get(40, 40).unwrap()) - 270.0).abs() < 0.01, "down to the west: 270°");
    assert_eq!(aspect(&grid(|_, _| 5.0)).get(40, 40), None, "flat ground faces nowhere");
}

#[test]
fn water_runs_down_a_valley_into_one_stream() {
    // A valley along y, falling to the south, its floor on a column of cell middles.
    let g = grid(|x, y| 0.5 * (x - 10.125).abs() + 0.1 * y);
    let d = drainage(&g, 60).unwrap();
    assert_eq!(d.streams.len(), 1, "{:?}", d.streams.iter().map(Vec::len).collect::<Vec<_>>());
    let s = &d.streams[0];
    assert!(s.iter().all(|p| (p[0] - 10.125).abs() < 0.6), "along the valley floor");
    assert!(s.first().unwrap()[1] > s.last().unwrap()[1], "running south");
    // The most water leaves at the valley's southern end.
    let most = d.accumulation.values.iter().filter(|v| !v.is_nan()).fold(0.0f32, |a, b| a.max(*b));
    assert!(most > 1000.0);
}

#[test]
fn a_pit_is_filled_and_drains() {
    // A plane falling east, with a pit 2 m deep.
    let g = grid(|x, y| 0.1 * (20.0 - x) - (2.0 - ((x - 10.0).powi(2) + (y - 10.0).powi(2)).sqrt()).max(0.0));
    let d = drainage(&g, 1_000_000).unwrap();
    // Every cell's water leaves at the grid's edge: no pit holds any.
    let cells = g.values.iter().filter(|v| !v.is_nan()).count() as f64;
    assert!(d.outlets.iter().all(|(c, r)| *c == 0 || *r == 0 || *c == g.cols - 1 || *r == g.rows - 1), "an outlet inside the grid");
    let out: f64 = d.outlets.iter().map(|(c, r)| f64::from(d.accumulation.get(*c, *r).unwrap_or(0.0))).sum();
    assert!((out - cells).abs() < 0.5, "{out} of {cells}");
}

#[test]
fn a_flood_fills_a_bowl_to_its_level() {
    let g = grid(|x, y| 0.05 * ((x - 10.0).powi(2) + (y - 10.0).powi(2)));
    let f = flood(&g, 2.0, None).unwrap();
    let r2: f64 = 2.0 / 0.05;
    let area = std::f64::consts::PI * r2;
    let volume = std::f64::consts::PI * (2.0 * r2 - 0.05 * r2 * r2 / 2.0);
    assert!((f.area - area).abs() / area < 0.03, "{} against {area}", f.area);
    assert!((f.volume - volume).abs() / volume < 0.03, "{} against {volume}", f.volume);
    assert_eq!(f.depth.get(0, 0), None, "dry ground has no depth");
    let none = flood(&g, -1.0, None).unwrap();
    assert_eq!((none.area, none.volume), (0.0, 0.0));
}

#[test]
fn a_flood_from_a_place_stays_in_its_basin() {
    // Two bowls, a ridge 3 m high between them.
    let g = grid(|x, y| 0.08 * ((x - 5.0).powi(2).min((x - 15.0).powi(2)) + (y - 10.0).powi(2)));
    let everywhere = flood(&g, 1.0, None).unwrap();
    let west = flood(&g, 1.0, Some([5.0, 10.0])).unwrap();
    assert!((west.area * 2.0 - everywhere.area).abs() / everywhere.area < 0.02, "one bowl of two");
    assert!(flood(&g, 1.0, Some([10.0, 1.0])).unwrap_err().contains("above"), "a place above the water");
}

#[test]
fn grids_from_grids_are_results() {
    use alidian_core::analysis::{NamedGrid, Outcome};
    use alidian_core::io::MemSource;
    use alidian_core::octree::{self, BuildOpts};
    use alidian_core::session::Session;
    use serde_json::{json, Value};
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    for g in [grid(|x, y| 0.5 * (x - 10.125).abs() + 0.1 * y), grid(|_, _| 0.0)] {
        s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
        let job = s.take_analyses()[0].0;
        let outcome = Outcome { message: "A grid.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
        s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    }
    let last = |s: &Session| -> Value { serde_json::from_str::<Value>(&s.snapshot("analysis")).unwrap()["results"].as_array().unwrap().last().unwrap().clone() };
    s.run("analysis.slope", &json!({ "result": 1 })).unwrap();
    assert_eq!(last(&s)["grids"].as_array().unwrap().iter().map(|g| g["name"].as_str().unwrap()).collect::<Vec<_>>(), vec!["Slope", "Aspect"]);
    s.run("analysis.cutfill", &json!({ "a": { "result": 1 }, "b": { "result": 2 } })).unwrap();
    let cf = last(&s);
    assert_eq!(cf["grids"][0]["name"], "Cut/fill");
    assert!(cf["message"].as_str().unwrap().contains("cut"), "{}", cf["message"]);
    s.run("analysis.drainage", &json!({ "result": 1, "threshold": 60 })).unwrap();
    let objects: Value = serde_json::from_str(&s.snapshot("draw")).unwrap();
    assert_eq!(objects["objects"].as_array().unwrap().iter().filter(|o| o["label"] == "stream").count(), 1);
    assert_eq!(last(&s)["grids"][0]["name"], "Flow");
    s.run("analysis.flood", &json!({ "result": 1, "level": 1.0 })).unwrap();
    let f = last(&s);
    assert_eq!(f["grids"][0]["name"], "Flood depth");
    s.run("analysis.flood", &json!({ "result": 2, "level": -1.0 })).unwrap();
    assert!(last(&s)["message"].as_str().unwrap().contains("nothing floods"));
}
