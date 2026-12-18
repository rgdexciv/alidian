//! seg.paint paints every point of the cloud inside a box or outline, by its
//! class and height when asked, whatever the camera shows: the brush only
//! reaches what is loaded at the current zoom, an agent's command must not
//! depend on where the camera happens to be.

use alidian_core::analysis::query::{inside, Ask};
use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

const C: [f64; 3] = [512_000.0, 4_649_000.0, 100.0];

/// The query tests' site: 441 ground points (class 2) and a cube of 125
/// building points (class 6) from (10, 10, 100) to (12, 12, 102).
fn site() -> Built {
    let (mut points, mut class) = (Vec::new(), Vec::new());
    for y in 0..21 {
        for x in 0..21 {
            points.push([C[0] + f64::from(x), C[1] + f64::from(y), C[2]]);
            class.push(2);
        }
    }
    for k in 0..5 {
        for j in 0..5 {
            for i in 0..5 {
                points.push([C[0] + 10.0 + f64::from(i) * 0.5, C[1] + 10.0 + f64::from(j) * 0.5, C[2] + f64::from(k) * 0.5]);
                class.push(6);
            }
        }
    }
    octree::build(&mut MemSource::new(points).with_class(class), &BuildOpts { grid: 4, max_leaf: 64, ..BuildOpts::default() }, &mut |_| {}).unwrap()
}

fn session(b: &Built) -> (Session, u32) {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", b.tree.clone());
    (s, scene)
}

/// What the cloud's worker does.
fn work(s: &mut Session, b: &Built) {
    for (job, _, spec) in s.take_analyses() {
        let job_spec: Job = serde_json::from_str(&spec).unwrap();
        let out: Outcome = run(&job_spec, &MemoryCloud::new(&b.tree, &b.chunks), &mut |_| {}).unwrap();
        s.analysis_done(job, &serde_json::to_string(&out).unwrap()).unwrap();
    }
}

fn painted(s: &Session, scene: u32, label: &str) -> usize {
    (0..566).filter(|i| s.painted_class(scene, *i).as_deref() == Some(label)).count()
}

const CUBE: (f64, f64) = (9.75, 12.25);

fn square() -> Value {
    json!({ "min": [C[0] + CUBE.0, C[1] + CUBE.0], "max": [C[0] + CUBE.1, C[1] + CUBE.1] })
}

#[test]
fn every_point_inside_is_painted_whatever_is_loaded() {
    let b = site();
    let (mut s, scene) = session(&b);
    assert!(s.loaded_keys().is_empty(), "nothing of the cloud is loaded");
    let mut args = square();
    args["label"] = json!("Building");
    let started = s.run("seg.paint", &args).unwrap();
    assert!(started["job"].is_u64());
    work(&mut s, &b);
    assert_eq!(painted(&s, scene, "building"), 134, "the cube's 125 and the 9 ground points under it");
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("Painted 134 points Building"), "{status}");
}

#[test]
fn only_the_classes_asked_for_and_within_a_height_range() {
    let b = site();
    let (mut s, scene) = session(&b);
    let mut args = square();
    args["label"] = json!("building");
    args["classes"] = json!([6]);
    s.run("seg.paint", &args).unwrap();
    work(&mut s, &b);
    assert_eq!(painted(&s, scene, "building"), 125);
    let mut ground = json!({ "polygon": [[C[0] - 1.0, C[1] - 1.0], [C[0] + 21.0, C[1] - 1.0], [C[0] + 21.0, C[1] + 21.0], [C[0] - 1.0, C[1] + 21.0]], "label": "Ground", "classes": [2] });
    s.run("seg.paint", &ground).unwrap();
    work(&mut s, &b);
    assert_eq!(painted(&s, scene, "ground"), 441);
    // The cube's top layer only, by height.
    ground = square();
    ground["label"] = json!("Vegetation");
    ground["z"] = json!([101.75, 103.0]);
    s.run("seg.paint", &ground).unwrap();
    work(&mut s, &b);
    assert_eq!(painted(&s, scene, "vegetation"), 25);
    assert_eq!(painted(&s, scene, "building"), 100);
}

#[test]
fn it_is_one_undo_step_and_null_clears() {
    let b = site();
    let (mut s, scene) = session(&b);
    let mut args = square();
    args["label"] = json!("Building");
    s.run("seg.paint", &args).unwrap();
    work(&mut s, &b);
    assert_eq!(painted(&s, scene, "building"), 134);
    s.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(painted(&s, scene, "building"), 0, "one undo takes the whole paint back");
    s.run("edit.redo", &Value::Null).unwrap();
    assert_eq!(painted(&s, scene, "building"), 134);
    args["label"] = Value::Null;
    s.run("seg.paint", &args).unwrap();
    work(&mut s, &b);
    assert_eq!(painted(&s, scene, "building"), 0, "a null label clears what is painted inside");
}

#[test]
fn a_bad_paint_is_refused_before_any_work() {
    let b = site();
    let (mut s, _) = session(&b);
    for (args, words) in [
        (json!({ "min": [C[0], C[1]], "max": [C[0] + 1.0, C[1] + 1.0], "label": "Spaceship" }), "no label"),
        (json!({ "min": [C[0], C[1]], "max": [C[0] + 1.0, C[1] + 1.0], "label": "Car" }), "points label"),
        (json!({ "min": [C[0], C[1]], "max": [C[0] + 1.0, C[1] + 1.0] }), "\"label\""),
        (json!({ "label": "Ground" }), "place"),
        (json!({ "min": [C[0], C[1]], "max": [C[0] + 1.0, C[1] + 1.0], "label": "Ground", "classes": [300] }), "class"),
    ] {
        let why = s.run("seg.paint", &args).expect_err(&format!("{args} is refused"));
        assert!(why.contains(words), "{args}: {why}");
    }
    assert!(s.take_analyses().is_empty(), "nothing went to the worker");
}

#[test]
fn too_many_points_are_refused() {
    let b = site();
    let cloud = MemoryCloud::new(&b.tree, &b.chunks);
    let ask: Ask = serde_json::from_value(json!({ "query": "region", "min": [C[0] - 1.0, C[1] - 1.0], "max": [C[0] + 21.0, C[1] + 21.0] })).unwrap();
    let why = inside(&ask, None, 100, &cloud, &mut |_| {}).unwrap_err();
    assert!(why.contains("566") && why.contains("smaller place"), "{why}");
    assert_eq!(inside(&ask, None, 1_000, &cloud, &mut |_| {}).unwrap().len(), 566);
}

#[test]
fn the_processing_log_has_it() {
    let b = site();
    let (mut s, _) = session(&b);
    let mut args = square();
    args["label"] = json!("Building");
    s.run("seg.paint", &args).unwrap();
    work(&mut s, &b);
    let log: Vec<String> = s.process_log().iter().map(|e| e.command.clone()).collect();
    assert_eq!(log, ["seg.paint"]);
    assert!(s.process_log()[0].answer.contains("134"), "the log keeps how many were painted: {:?}", s.process_log()[0]);
}
