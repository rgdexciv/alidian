//! Curbs: where the ground steps up by a kerb's height within two cells,
//! traced as lines with their step; ramps and walls are not curbs.

use alidian_core::analysis::extract::curbs;
use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// 20 by 10 m in 10 cm cells, at heights `z(x, y)`.
fn ground(z: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [20.0, 10.0], 0.1).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, z(x, y) as f32);
        }
    }
    g
}

fn length(line: &[[f64; 3]]) -> f64 {
    line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

#[test]
fn a_kerb_beside_a_road_is_traced() {
    // The road at 10 m; the pavement 15 cm up from y = 5 m.
    let g = ground(|_, y| if y < 5.0 { 10.0 } else { 10.15 });
    let found = curbs(&g, 0.05, 0.35).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    let (line, step) = &found[0];
    assert!(length(line) > 18.0, "{}", length(line));
    assert!((step - 0.15).abs() < 0.01, "{step}");
    assert!(line.iter().all(|p| (p[1] - 5.0).abs() < 0.15), "{line:?}");
}

#[test]
fn a_ramp_and_a_wall_are_not_curbs() {
    // A ramp rising 1 in 2, and a wall 1 m high.
    assert!(curbs(&ground(|_, y| 10.0 + 0.5 * y), 0.05, 0.35).unwrap().is_empty());
    assert!(curbs(&ground(|_, y| if y < 5.0 { 10.0 } else { 11.0 }), 0.05, 0.35).unwrap().is_empty());
    assert!(curbs(&ground(|_, _| 10.0), 0.35, 0.05).unwrap_err().contains("step"));
}

#[test]
fn curbs_are_drawn_with_their_heights() {
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20) * 0.5, 10.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("street.las", built.tree);
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: ground(|_, y| if y < 5.0 { 10.0 } else { 10.15 }) }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    s.run("analysis.curbs", &json!({ "result": 1 })).unwrap();
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let curb = project["objects"].as_array().unwrap().iter().find(|o| o["label"] == "curb").expect("a curb line").clone();
    assert_eq!(curb["shape"]["kind"], "polyline");
    assert!((curb["attrs"]["height"].as_f64().unwrap() - 0.15).abs() < 0.01);
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let message = all["results"].as_array().unwrap().last().unwrap()["message"].as_str().unwrap().to_string();
    assert!(message.starts_with("1 curb traced"), "{message}");
    assert!(message.ends_with("From DTM of street.las (result 1)."), "{message}");
}
