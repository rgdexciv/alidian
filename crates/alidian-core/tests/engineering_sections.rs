//! Cross-sections across a line, every so far, so wide.

use alidian_core::analysis::chart::sections;
use alidian_core::analysis::Grid;

fn valley() -> Grid {
    let mut g = Grid::new([0.0, 0.0], [20.0, 10.0], 0.5).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, _] = g.centre(c, r);
            g.set(c, r, (0.5 * (x - 10.0).abs()) as f32);
        }
    }
    g
}

#[test]
fn sections_across_a_valley_show_its_shape() {
    let found = sections(&valley(), &[[10.0, 1.0, 0.0], [10.0, 9.0, 0.0]], 2.0, 8.0, 0.25).unwrap();
    let stations: Vec<f64> = found.iter().map(|(s, _)| *s).collect();
    assert_eq!(stations, vec![0.0, 2.0, 4.0, 6.0, 8.0]);
    for (s, chart) in &found {
        assert!(chart.title.contains(&format!("{s:.2}")), "{}", chart.title);
        let first = chart.line.first().unwrap();
        let last = chart.line.last().unwrap();
        assert!((first[0] + 4.0).abs() < 1e-9 && (last[0] - 4.0).abs() < 1e-9, "offsets from -4 to 4");
        for p in &chart.line {
            // Exact between cell middles; within half a cell of the tip the grid holds its cells' 0.125.
            let tolerance = if p[0].abs() < 0.25 { 0.13 } else { 1e-3 };
            assert!((p[1] - 0.5 * p[0].abs()).abs() < tolerance, "the valley's V at offset {}: {}", p[0], p[1]);
        }
    }
}

#[test]
fn too_many_sections_are_refused() {
    let no = sections(&valley(), &[[10.0, 1.0, 0.0], [10.0, 9.0, 0.0]], 0.01, 8.0, 0.25).unwrap_err();
    assert!(no.contains("at most"), "{no}");
    assert!(sections(&valley(), &[[10.0, 1.0, 0.0], [10.0, 9.0, 0.0]], 2.0, 0.0, 0.25).is_err(), "a section needs a width");
}

#[test]
fn sections_are_kept_as_one_result() {
    use alidian_core::analysis::{NamedGrid, Outcome};
    use alidian_core::io::MemSource;
    use alidian_core::octree::{self, BuildOpts};
    use alidian_core::session::Session;
    use serde_json::{json, Value};
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20) * 0.5, 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let outcome = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: valley() }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "axis", "name": "Axis", "shape": { "kind": "polyline", "points": [[10.0, 1.0, 0.0], [10.0, 9.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("analysis.sections", &json!({ "result": 1, "line": "axis", "every": 2.0, "width": 8.0 })).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let last = topic["results"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["title"], "Sections");
    assert_eq!(last["charts"].as_array().unwrap().len(), 5);
    assert_eq!(last["tables"][0]["rows"].as_array().unwrap().len(), 5, "a row a station");
    let csv = s.result_csv(last["id"].as_u64().unwrap() as u32).unwrap();
    assert!(csv.contains("Section at 8.00 m"));
}
