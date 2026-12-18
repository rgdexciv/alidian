//! What agents look at, save, open and take back: the engine decides each
//! (what is marked and where, what a file holds and its name, what kind of
//! opening it is and whether the level allows it, what a checkpoint holds and
//! what a restore keeps); the page carries out the few things only it can.

mod draw_common;

use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

fn allowed(level: &str) -> Session {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.run("agents.level", &json!({ "level": level })).unwrap();
    s
}

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.agent(&json!({ "tool": tool, "args": args, "agent": "Test agent" }))
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], true, "{reply}");
    reply["value"].clone()
}

fn refused(reply: Value) -> String {
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"].as_str().unwrap().to_string()
}

fn things(s: &mut Session) {
    s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(2.0, 2.0, 0.0), at(6.0, 2.0, 0.0)] }, "name": "Kerb" })).unwrap();
    s.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": at(15.0, 15.0, 1.0), "size": [4.0, 2.0, 1.5] }, "label": "Car" })).unwrap();
    s.run("measure.add", &json!({ "kind": "distance", "points": [at(8.0, 8.0, 0.0), at(12.0, 8.0, 0.0)] })).unwrap();
    s.run("clip.box", &json!({ "center": at(10.0, 10.0, 0.0), "half": [3.0, 3.0, 5.0] })).unwrap();
    s.update(W / H, H);
}

#[test]
fn marks_number_everything_in_view() {
    let mut s = allowed("look");
    things(&mut s);
    let plan = ok(call(&mut s, "look", json!({ "marks": true })));
    assert_eq!(plan["page"], "look");
    assert!(plan["step"].is_u64());
    let marks = plan["marks"].as_array().unwrap();
    assert_eq!(marks.len(), 4, "{marks:?}");
    for (i, m) in marks.iter().enumerate() {
        assert_eq!(m["n"], i + 1);
        let (u, v) = (m["at"][0].as_f64().unwrap(), m["at"][1].as_f64().unwrap());
        assert!((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v), "{m}");
    }
    let kinds: Vec<&str> = marks.iter().map(|m| m["what"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"line") && kinds.contains(&"box") && kinds.contains(&"distance") && kinds.contains(&"clip"), "{kinds:?}");
    let car = marks.iter().find(|m| m["what"] == "box").unwrap();
    assert_eq!(car["label"], "car");
    assert_eq!(car["name"], "Car 1");
    // The mark sits where the thing is seen.
    let (x, y) = on_screen(&s, at(15.0, 15.0, 1.0));
    assert!((car["at"][0].as_f64().unwrap() * f64::from(W) - f64::from(x)).abs() < 2.0 && (car["at"][1].as_f64().unwrap() * f64::from(H) - f64::from(y)).abs() < 2.0);
    // What is out of view is left out.
    s.run("view.frame", &json!({ "center": at(2.0, 2.0, 0.0), "radius": 1.5 })).unwrap();
    s.update(W / H, H);
    let near = ok(call(&mut s, "look", json!({ "marks": true })));
    assert!(near["marks"].as_array().unwrap().len() < 4);
    // Without marks there are none.
    assert!(ok(call(&mut s, "look", json!({})))["marks"].as_array().unwrap().is_empty());
    assert!(refused(call(&mut s, "look", json!({ "view": 3 }))).contains("view"));
}

#[test]
fn ticks_only_from_above() {
    let mut s = allowed("look");
    s.run("view.iso", &Value::Null).unwrap();
    s.update(W / H, H);
    assert!(ok(call(&mut s, "look", json!({ "grid": true })))["ticks"].as_array().unwrap().is_empty());
    s.run("nav.topdown", &Value::Null).unwrap();
    s.run("view.fit", &Value::Null).unwrap();
    s.update(W / H, H);
    let ticks = ok(call(&mut s, "look", json!({ "grid": true })))["ticks"].as_array().unwrap().clone();
    let bottom: Vec<&Value> = ticks.iter().filter(|t| t["edge"] == "bottom").collect();
    let left: Vec<&Value> = ticks.iter().filter(|t| t["edge"] == "left").collect();
    assert!(bottom.len() >= 3 && left.len() >= 3, "{ticks:?}");
    // Each tick's text is the world coordinate under it.
    for t in &bottom {
        let x: f64 = t["text"].as_str().unwrap().parse().unwrap();
        let u = t["at"].as_f64().unwrap() as f32;
        let world = s.camera.ray(u, 0.5, W / H).0;
        assert!((f64::from(world.x) + s.origin()[0] - x).abs() < 0.05, "{t} against {}", f64::from(world.x) + s.origin()[0]);
    }
}

#[test]
fn saves_made_in_the_engine_come_back_whole() {
    let mut s = allowed("look");
    things(&mut s);
    let file = |s: &mut Session, args: Value| ok(call(s, "save", args))["file"].clone();
    let m = file(&mut s, json!({ "what": "measurements" }));
    assert_eq!(m["name"], "alidian-measurements.csv");
    assert_eq!(m["text"], s.measures_csv());
    for (format, ext, head) in [("geojson", "geojson", "{"), ("dxf", "dxf", "0"), ("obj", "obj", "")] {
        let d = file(&mut s, json!({ "what": "drawing", "format": format }));
        assert_eq!(d["name"], format!("alidian-drawing.{ext}"));
        assert!(d["text"].as_str().unwrap().starts_with(head));
    }
    let p = file(&mut s, json!({ "what": "project" }));
    assert_eq!(p["name"], "alidian-project.alidian");
    assert_eq!(p["text"], s.project_json());
    assert_eq!(file(&mut s, json!({ "what": "clips" }))["text"], s.clips_json());
    assert!(file(&mut s, json!({ "what": "labels" }))["text"].as_str().unwrap().contains("\"car\""));
    assert!(file(&mut s, json!({ "what": "metrics" }))["name"].as_str().unwrap().ends_with(".csv"));
    // Label files come as a zip, in base64: some points painted first.
    assert!(refused(call(&mut s, "save", json!({ "what": "label-files", "kind": "classes" }))).contains("painted"));
    s.run("label.pick", &json!({ "id": "ground", "geometry": "points" })).unwrap();
    s.run("seg.brush", &Value::Null).unwrap();
    let (from, to) = (on_screen(&s, at(8.0, 10.0, 0.0)), on_screen(&s, at(12.0, 10.0, 0.0)));
    drag(&mut s, from, to);
    let z = file(&mut s, json!({ "what": "label-files", "kind": "classes" }));
    assert_eq!(z["name"], "alidian-classes-labels.zip");
    assert!(z["base64"].as_str().unwrap().starts_with("UEsD"), "a zip starts PK\\3\\4");
    // Grids and tables of a result.
    let scene = s.scenes().next().unwrap().0;
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let mut g = Grid::new([CORNER[0], CORNER[1]], [CORNER[0] + 4.0, CORNER[1] + 3.0], 1.0).unwrap();
    g.set(0, 0, 100.0);
    s.analysis_done(job, &serde_json::to_string(&Outcome { message: "A grid.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() }).unwrap()).unwrap();
    let a = file(&mut s, json!({ "what": "grid", "result": 1 }));
    assert_eq!(a["name"], "alidian-grid-1-1.asc");
    assert!(a["text"].as_str().unwrap().starts_with("ncols"));
    assert!(refused(call(&mut s, "save", json!({ "what": "grid", "result": 7 }))).contains("7"));
    assert!(refused(call(&mut s, "save", json!({ "what": "sculpture" }))).contains("measurements"));
}

#[test]
fn saves_the_page_makes_come_back_as_plans() {
    let mut s = allowed("look");
    let scene = s.scenes().next().unwrap().0;
    let cloud = ok(call(&mut s, "save", json!({ "what": "cloud", "format": "laz" })));
    assert_eq!(cloud["page"], "export");
    assert_eq!(cloud["scene"], scene);
    assert_eq!(cloud["format"], "laz");
    assert_eq!(cloud["name"], "yard-export.laz");
    assert!(cloud["step"].is_u64());
    assert!(refused(call(&mut s, "save", json!({ "what": "cloud", "format": "dwg" }))).contains("las"));
    assert_eq!(ok(call(&mut s, "save", json!({ "what": "picture", "scale": 2 })))["page"], "picture");
    let report = ok(call(&mut s, "save", json!({ "what": "report" })));
    assert_eq!(report["page"], "report");
    assert_eq!(report["name"], "alidian-report.html");
    // The page finishes the step it carried out.
    let step = report["step"].as_u64().unwrap();
    s.agent_done(step, true, "Saved alidian-report.html.");
    let agents: Value = serde_json::from_str(&s.snapshot("agents")).unwrap();
    assert_eq!(agents["steps"][0]["answer"], "Saved alidian-report.html.");
}

#[test]
fn open_is_gated_by_level_and_names_the_kind() {
    let mut look = allowed("look");
    assert!(refused(call(&mut look, "open", json!({ "files": [{ "name": "site.las", "size": 1000 }] }))).contains("Look only"));
    let mut s = allowed("work");
    let cases = [
        (json!([{ "name": "site.las", "size": 1000 }]), "cloud"),
        (json!([{ "name": "ortho.png", "size": 10 }, { "name": "ortho.pgw", "size": 1 }]), "orthophoto"),
        (json!([{ "name": "drive/velodyne/0001.bin", "size": 5 }, { "name": "drive/calib.txt", "size": 1 }]), "folder"),
    ];
    for (files, kind) in cases {
        let plan = ok(call(&mut s, "open", json!({ "files": files })));
        assert_eq!(plan["page"], "open");
        assert_eq!(plan["as"], kind, "{files}");
    }
    // Opening a project replaces the drawing: Full control.
    assert!(refused(call(&mut s, "open", json!({ "files": [{ "name": "job.alidian", "size": 10 }] }))).contains("Full control"));
    let mut full = allowed("full");
    assert_eq!(ok(call(&mut full, "open", json!({ "files": [{ "name": "job.alidian", "size": 10 }] })))["as"], "project");
    assert_eq!(ok(call(&mut full, "open", json!({ "files": [{ "name": "big.las", "size": 10 }], "fresh": true })))["fresh"], true);
    assert!(refused(call(&mut full, "open", json!({ "files": [] }))).contains("file"));
    assert!(refused(call(&mut full, "open", json!({ "files": [{ "name": "a.las", "size": 1 }], "as": "spreadsheet" }))).contains("cloud"));
}

#[test]
fn a_project_file_never_opens_under_another_kind() {
    // The page opens any .alidian file as a project, which replaces the
    // project: so it opens only as a project, at Full control.
    let mut s = allowed("work");
    for kind in ["cloud", "orthophoto", "labels", "controls", "packages"] {
        let why = refused(call(&mut s, "open", json!({ "files": [{ "name": "a.las", "size": 1 }, { "name": "Job.ALIDIAN", "size": 10 }], "as": kind })));
        assert!(why.contains("project"), "{kind}: {why}");
    }
    let mut full = allowed("full");
    assert!(refused(call(&mut full, "open", json!({ "files": [{ "name": "job.alidian", "size": 10 }], "as": "cloud" }))).contains("project"));
    assert_eq!(ok(call(&mut full, "open", json!({ "files": [{ "name": "job.alidian", "size": 10 }], "as": "project" })))["as"], "project");
}

#[test]
fn a_project_file_with_the_old_ending_is_still_a_project() {
    // Saved when the program was called Datum.
    let mut full = allowed("full");
    assert_eq!(ok(call(&mut full, "open", json!({ "files": [{ "name": "job.datum", "size": 10 }] })))["as"], "project");
    assert!(refused(call(&mut full, "open", json!({ "files": [{ "name": "Job.DATUM", "size": 10 }], "as": "cloud" }))).contains("project"));
}

#[test]
fn a_checkpoint_round_trips_measurements_and_clips() {
    let mut s = allowed("full");
    things(&mut s);
    let cp = ok(call(&mut s, "checkpoint", json!({})));
    let (project, clips) = (cp["project"].as_str().unwrap().to_string(), cp["clips"].as_str().unwrap().to_string());
    s.run("measure.clear", &Value::Null).unwrap();
    s.run("clip.clear", &Value::Null).unwrap();
    s.run("draw.select_all", &Value::Null).unwrap();
    s.run("draw.delete", &Value::Null).unwrap();
    assert!(s.measures().is_empty());
    let back = ok(call(&mut s, "restore", json!({ "project": project, "clips": clips })));
    assert_eq!(back["restored"], true);
    assert_eq!(s.measures().len(), 1);
    assert_eq!(objects(&s).len(), 2);
    let clip: Value = serde_json::from_str(&s.snapshot("clip")).unwrap();
    assert_eq!(clip["items"].as_array().map_or(0, Vec::len), 1, "{clip}");
    // A restore is one step, undone like any open.
    s.run("edit.undo", &Value::Null).unwrap();
    assert!(objects(&s).is_empty());
}

#[test]
fn restore_keeps_put_back_results_and_says_what_it_cannot() {
    let mut s = allowed("full");
    let cp = ok(call(&mut s, "checkpoint", json!({})));
    // A classification came back with a put-back kept by the worker.
    let scene = s.scenes().next().unwrap().0;
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "classify" } })).unwrap();
    let job = s.take_analyses()[0].0;
    s.analysis_done(job, &serde_json::to_string(&Outcome { message: "Classified.".into(), undo: Some(3), updated: 10, ..Outcome::default() }).unwrap()).unwrap();
    let back = ok(call(&mut s, "restore", json!({ "project": cp["project"], "clips": cp["clips"] })));
    assert_eq!(back["kept"], json!([1]), "the classification keeps its put-back: {back}");
    assert!(back["note"].as_str().unwrap().contains("analysis.undo"));
    let analysis: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert_eq!(analysis["results"][0]["undo"], 3);
    assert_eq!(s.process_log().last().unwrap().command, "checkpoint.restore");
}

#[test]
fn restore_needs_full_control() {
    let mut s = allowed("work");
    let cp = ok(call(&mut s, "checkpoint", json!({})));
    assert!(refused(call(&mut s, "restore", json!({ "project": cp["project"], "clips": cp["clips"] }))).contains("Full control"));
    let mut full = allowed("full");
    assert!(refused(call(&mut full, "restore", json!({ "project": "not a project", "clips": "[]" }))).contains("project"));
}

#[test]
fn look_and_save_are_refused_when_stopped() {
    let mut s = allowed("full");
    s.run("agents.stop", &Value::Null).unwrap();
    for tool in ["look", "save", "open", "checkpoint", "restore"] {
        assert!(refused(call(&mut s, tool, json!({ "what": "project" }))).contains("Stopped"), "{tool}");
    }
}
