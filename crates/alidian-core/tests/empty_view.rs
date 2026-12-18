//! With no cloud open the page hides every panel and the toolbar, so nothing
//! the project holds may be drawn then: a measurement, a drawing or a clip
//! shown on the empty view could be neither picked nor deleted.

use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

fn yard() -> alidian_core::octree::Octree {
    let corner = [512_000.0, 4_649_000.0, 100.0];
    let mut points = Vec::new();
    for y in 0..21 {
        for x in 0..21 {
            points.push([corner[0] + f64::from(x), corner[1] + f64::from(y), corner[2] + f64::from(x) * 0.5]);
        }
    }
    let mut src = MemSource::new(points);
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

/// A project holding a slope measurement and a drawn line in the yard.
fn project() -> String {
    let (x, y, z) = (512_000.0, 4_649_000.0, 100.0);
    json!({
        "alidian": "project",
        "version": 1,
        "objects": [{ "id": "a", "name": "Line 1", "shape": { "kind": "polyline", "points": [[x + 2.0, y + 2.0, z], [x + 9.0, y + 5.0, z]] } }],
        "measures": [{ "kind": "slope", "name": "Slope 1", "points": [[x + 4.0, y + 4.0, z + 2.0], [x + 12.0, y + 10.0, z + 6.0]] }],
    })
    .to_string()
}

fn session() -> Session {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s
}

fn drawn(s: &Session) -> bool {
    let over = s.view_overlay(0);
    !over.lines.is_empty() || !over.tris.is_empty()
}

#[test]
fn what_a_closed_cloud_leaves_is_not_drawn_on_the_empty_view() {
    let mut s = session();
    let scene = s.scene_open("yard", yard());
    s.project_load(&project(), false).unwrap();
    s.update(W / H, H);
    assert!(drawn(&s), "with the cloud open the measurement and the line are drawn");
    assert_eq!(s.labels().len(), 1, "and the slope is labelled");

    s.scene_close(scene);
    s.update(W / H, H);
    assert!(!drawn(&s), "with no cloud open nothing is drawn over the empty view");
    assert!(s.labels().is_empty(), "and no label is written on it");
    assert_eq!(s.measures().len(), 1, "the measurement is still in the project");

    // Opening a cloud again brings it back, where the Measure panel can delete it.
    s.scene_open("yard", yard());
    s.update(W / H, H);
    assert!(drawn(&s));
    assert_eq!(s.labels().len(), 1);
    s.run("measure.clear", &Value::Null).unwrap();
    assert!(s.measures().is_empty());
}

#[test]
fn a_surface_shown_is_not_drawn_once_its_cloud_is_closed() {
    use alidian_core::analysis::{Grid, NamedGrid, Outcome};
    let mut s = session();
    let scene = s.scene_open("yard", yard());
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let mut g = Grid::new([512_000.0, 4_649_000.0], [512_004.0, 4_649_003.0], 1.0).unwrap();
    for r in 0..3 {
        for c in 0..4 {
            g.set(c, r, 100.0 + (c + r) as f32);
        }
    }
    let outcome = Outcome { message: "A grid.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    s.run("analysis.show", &json!({ "result": 1, "grid": 0 })).unwrap();
    assert!(s.surface_draw().is_some());
    let shown = s.surface_key();

    s.scene_close(scene);
    assert_ne!(s.surface_key(), shown, "the view knows to let the surface go");
    assert!(s.surface_draw().is_none(), "no surface over the empty view");

    s.scene_open("yard", yard());
    assert!(s.surface_draw().is_some(), "back with a cloud, where Results can hide it");
}

#[test]
fn a_project_that_comes_back_without_its_cloud_draws_nothing() {
    // After a reload the project returns before any cloud is opened again.
    let mut s = session();
    s.project_load(&project(), false).unwrap();
    s.update(W / H, H);
    assert!(!drawn(&s));
    assert!(s.labels().is_empty());
    assert_eq!(s.measures().len(), 1, "kept for when a cloud is opened");
}
