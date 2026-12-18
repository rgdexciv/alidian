//! DTM from the ground points (with breaklines burned in and gaps filled so
//! far), DSM from the highest points.

use alidian_core::analysis::{run, Grid, Job, MemoryCloud};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};

fn build(points: &[([f64; 3], u8)]) -> Built {
    let src = MemSource::new(points.iter().map(|(p, _)| *p).collect()).with_class(points.iter().map(|(_, c)| *c).collect());
    let mut src = src;
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn grid_of(job: Job, built: &Built) -> Result<Grid, String> {
    let outcome = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {})?;
    assert!(!outcome.message.is_empty());
    Ok(outcome.grids.into_iter().next().expect("a grid").grid)
}

fn plane(x: f64, y: f64) -> f64 {
    0.1 * x + 0.05 * y + 3.0
}

#[test]
fn a_dtm_of_a_plane_matches_it() {
    let mut points = Vec::new();
    for i in 0..160 {
        for j in 0..120 {
            let (x, y) = (f64::from(i) * 0.25, f64::from(j) * 0.25);
            points.push(([x, y, plane(x, y)], 2));
        }
    }
    // A tree above the ground is not ground.
    points.push(([10.1, 10.1, 20.0], 5));
    let g = grid_of(Job::Dtm { cell: 1.0, fill: 0.0, breaklines: Vec::new() }, &build(&points)).unwrap();
    let mut worst = 0.0f64;
    for r in 0..g.rows {
        for c in 0..g.cols {
            if let Some(v) = g.get(c, r) {
                let [x, y] = g.centre(c, r);
                worst = worst.max((f64::from(v) - plane(x, y)).abs());
            }
        }
    }
    assert!(worst < 0.01, "worst {worst} m off the plane");
    assert!(g.get(10, 10).is_some());
}

#[test]
fn a_dtm_needs_ground_points() {
    let points: Vec<([f64; 3], u8)> = (0..400).map(|i| ([f64::from(i % 20), f64::from(i / 20), 0.0], 1)).collect();
    let no = grid_of(Job::Dtm { cell: 1.0, fill: 10.0, breaklines: Vec::new() }, &build(&points)).unwrap_err();
    assert!(no.contains("Classify"), "{no}");
}

#[test]
fn gaps_are_filled_only_so_far() {
    // Ground west of x = 20 and east of x = 32; between them, none (a building, say).
    let mut points: Vec<([f64; 3], u8)> = Vec::new();
    for i in 0..160 {
        for j in 0..40 {
            let x = f64::from(i) * 0.25;
            points.push(([x, f64::from(j) * 0.25, 1.0], if (20.0..32.0).contains(&x) { 6 } else { 2 }));
        }
    }
    let g = grid_of(Job::Dtm { cell: 1.0, fill: 5.0, breaklines: Vec::new() }, &build(&points)).unwrap();
    assert!((f64::from(g.at(22.5, 5.0).expect("filled 2.5 m in")) - 1.0).abs() < 1e-4);
    assert!(g.at(24.5, 5.0).is_some(), "filled 4.5 m in from the west");
    assert!(g.at(25.5, 5.0).is_none(), "not 6 m from the last ground cell");
    assert!(g.at(26.5, 5.0).is_none());
    assert!(g.at(27.5, 5.0).is_some(), "filled 4.5 m in from the east");
}

#[test]
fn a_breakline_is_burned_in() {
    let mut points: Vec<([f64; 3], u8)> = Vec::new();
    for i in 0..81 {
        for j in 0..81 {
            points.push(([f64::from(i) * 0.25, f64::from(j) * 0.25, 0.0], 2));
        }
    }
    // A wall's top drawn as a line 2 m up, across the middle; and one far away.
    let breaklines = vec![vec![[5.0, 10.2, 2.0], [15.0, 10.2, 2.0]], vec![[1e7, 1e7, 0.0], [1e7 + 5.0, 1e7, 0.0]]];
    let g = grid_of(Job::Dtm { cell: 1.0, fill: 0.0, breaklines }, &build(&points)).unwrap();
    for x in [5.5, 8.5, 12.5, 14.5] {
        assert!((f64::from(g.at(x, 10.5).unwrap()) - 2.0).abs() < 1e-4, "on the line at x {x}");
    }
    assert!(f64::from(g.at(10.5, 12.5).unwrap()).abs() < 1e-4, "off the line");
    assert!(f64::from(g.at(17.5, 10.5).unwrap()).abs() < 1e-4, "past its end");
}

#[test]
fn a_dsm_keeps_the_highest_point() {
    let mut points: Vec<([f64; 3], u8)> = Vec::new();
    for i in 0..61 {
        for j in 0..61 {
            let (x, y) = (f64::from(i) * 0.25, f64::from(j) * 0.25);
            points.push(([x, y, 0.0], 2));
            if (5.0..8.0).contains(&x) && (5.0..8.0).contains(&y) {
                points.push(([x, y, 5.0], 6));
            }
        }
    }
    points.push(([12.1, 12.1, 50.0], 7));
    let g = grid_of(Job::Dsm { cell: 1.0 }, &build(&points)).unwrap();
    assert!((f64::from(g.at(6.5, 6.5).unwrap()) - 5.0).abs() < 1e-4, "the roof");
    assert!(f64::from(g.at(2.5, 2.5).unwrap()).abs() < 1e-4, "the ground");
    assert!(f64::from(g.at(12.5, 12.5).unwrap()).abs() < 1e-4, "noise left out");
}

#[test]
fn the_dtm_takes_the_lines_drawn_as_breaklines() {
    use alidian_core::session::Session;
    use serde_json::{json, Value};
    let mut s = Session::new();
    s.scene_open("site.las", build(&[([0.0, 0.0, 0.0], 2), ([10.0, 10.0, 0.0], 2), ([0.0, 10.0, 0.0], 2)]).tree);
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([
        { "id": "b1", "name": "Breakline 1", "label": "breakline", "shape": { "kind": "polyline", "points": [[1.0, 1.0, 2.0], [5.0, 5.0, 2.0]] } },
        { "id": "l1", "name": "Line 1", "shape": { "kind": "polyline", "points": [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]] } }
    ]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("analysis.dtm", &json!({ "cell": 0.5 })).unwrap();
    let job: Value = serde_json::from_str(&s.take_analyses()[0].2).unwrap();
    assert_eq!((job["kind"].as_str(), job["cell"].as_f64()), (Some("dtm"), Some(0.5)));
    assert_eq!(job["breaklines"], json!([[[1.0, 1.0, 2.0], [5.0, 5.0, 2.0]]]), "only the line drawn as a breakline");
}
