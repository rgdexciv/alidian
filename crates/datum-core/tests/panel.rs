use datum_core::command;
use datum_core::io::MemSource;
use datum_core::layout::PANELS;
use datum_core::octree::{self, BuildOpts};
use datum_core::session::Session;
use serde_json::{json, Value};

fn session() -> Session {
    let points = (0..2000).map(|i| [(i % 50) as f64, (i / 50) as f64, (i % 7) as f64 * 0.3]).collect();
    let mut src = MemSource::new(points).with_intensity((0..2000).map(|i| i as u16).collect());
    let tree = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap().tree;
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.scene_open("yard.las", tree);
    s
}

fn panels(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("panels")).unwrap()
}

/// Every widget in a tree of widgets, outermost first.
fn walk<'a>(widget: &'a Value, out: &mut Vec<&'a Value>) {
    out.push(widget);
    for key in ["items", "widgets"] {
        if let Some(children) = widget.get(key).and_then(Value::as_array) {
            children.iter().for_each(|c| walk(c, out));
        }
    }
}

/// Every widget of one panel, or of a list of panels.
fn widgets(panels: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    match panels.as_array() {
        Some(list) => list.iter().for_each(|panel| walk(panel, &mut out)),
        None => walk(panels, &mut out),
    }
    out
}

fn panel<'a>(panels: &'a Value, id: &str) -> &'a Value {
    panels.as_array().unwrap().iter().find(|p| p["id"] == id).expect("the panel exists")
}

#[test]
fn there_is_a_panel_for_every_place_in_the_layout() {
    let s = session();
    let all = panels(&s);
    let ids: Vec<&str> = all.as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect();
    assert_eq!(ids, PANELS);
    assert!(all.as_array().unwrap().iter().all(|p| !p["title"].as_str().unwrap().is_empty() && !p["widgets"].as_array().unwrap().is_empty()));
}

#[test]
fn every_widget_runs_a_command_that_exists_and_works() {
    let mut s = session();
    s.run("clip.box", &Value::Null).unwrap();
    s.run("clip.slab", &Value::Null).unwrap();
    s.run("clip.height", &Value::Null).unwrap();
    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    let job = s.job_begin("other.las");
    s.job_fail(job, "This is not a LAS file.");
    let all = panels(&s);
    let mut ran = 0;
    for widget in widgets(&all) {
        let mut runs: Vec<&Value> = widget.get("run").into_iter().collect();
        if let Some(options) = widget.get("options").and_then(Value::as_array) {
            runs.extend(options.iter().filter(|o| o.is_object() && o["disabled"] != true).filter_map(|o| o.get("run")));
        }
        for run in runs {
            let id = run["id"].as_str().unwrap();
            assert!(command::find(id).is_some(), "{id} is not a command (widget {widget})");
            if run.get("arg").is_none() && widget["disabled"] != true {
                // A widget with no value of its own must work as it stands.
                let mut fresh = session();
                fresh.run("clip.box", &Value::Null).unwrap();
                fresh.run("clip.slab", &Value::Null).unwrap();
                fresh.run("clip.height", &Value::Null).unwrap();
                let job = fresh.job_begin("other.las");
                fresh.job_fail(job, "x");
                assert!(fresh.run(id, &run["args"]).is_ok(), "{id} with {} failed", run["args"]);
                ran += 1;
            }
        }
    }
    assert!(ran > 30, "only {ran} widgets were tried");
}

#[test]
fn widgets_with_a_value_send_it_under_their_own_name() {
    let mut s = session();
    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    let all = panels(&s);
    let find = |label: &str| widgets(&all).into_iter().find(|w| w["label"] == label && w.get("run").is_some()).unwrap_or_else(|| panic!("no widget labelled {label}")).clone();
    // What the page does: put the widget's value into the arguments and run.
    let send = |s: &mut Session, widget: &Value, value: Value| {
        let mut args = widget["run"]["args"].clone();
        args[widget["run"]["arg"].as_str().unwrap()] = value;
        s.run(widget["run"]["id"].as_str().unwrap(), &args)
    };
    send(&mut s, &find("Point size"), json!(5)).unwrap();
    assert_eq!(s.settings().point_px, 5.0);
    send(&mut s, &find("Depth shading"), json!(2.5)).unwrap();
    assert_eq!(s.settings().edl, 2.5);
    send(&mut s, &find("Colour ramp"), json!("Heat")).unwrap();
    assert_eq!(s.settings().ramp, "Heat");
    send(&mut s, &find("Range to"), json!(1.25)).unwrap();
    let look: Value = serde_json::from_str(&s.snapshot("look")).unwrap();
    assert_eq!(look["range"]["max"], 1.25);
    assert_eq!(look["range"]["auto"], false);
}

#[test]
fn panels_show_what_the_session_holds() {
    let mut s = session();
    let all = panels(&s);
    let look = panel(&all, "look");
    let modes = widgets(look).into_iter().find(|w| w["label"] == "Colour by" && w["w"] == "choice").unwrap().clone();
    let on: Vec<&str> = modes["options"].as_array().unwrap().iter().filter(|o| o["on"] == true).map(|o| o["label"].as_str().unwrap()).collect();
    assert_eq!(on, ["Intensity"], "the cloud has intensity and no colour");
    let colour = modes["options"].as_array().unwrap().iter().find(|o| o["label"] == "True colour").unwrap();
    assert_eq!(colour["disabled"], true);
    assert!(colour["title"].as_str().unwrap().contains("no colour"));

    let files = panel(&all, "files");
    assert!(widgets(files).iter().any(|w| w["w"] == "action" && w["what"] == "open"));
    let job = s.job_begin("road.laz");
    s.job_progress(job, 0.4);
    let reading = panels(&s);
    let card = widgets(panel(&reading, "files")).into_iter().find(|w| w["testid"] == "job").unwrap().clone();
    assert_eq!(card["state"], "reading");
    assert_eq!(card["title"], "road.laz");
    assert!(widgets(&card).iter().any(|w| w["w"] == "progress"));

    let rev = s.revision("panels");
    s.run("measure.distance", &Value::Null).unwrap();
    assert_ne!(s.revision("panels"), rev, "the panels change when anything they show does");
    let measuring = panels(&s);
    assert!(widgets(panel(&measuring, "measure")).iter().any(|w| w["testid"] == "measure-hint" && w["text"] == "Click the first point."));

    let tools = panel(&measuring, "tools");
    let export = widgets(tools).into_iter().find(|w| w["what"] == "export").unwrap().clone();
    assert_eq!(export["args"], json!({ "scene": 0, "name": "yard.las", "format": "las" }));
    s.run("export.format", &json!({ "format": "ply" })).unwrap();
    assert!(s.run("export.format", &json!({ "format": "exe" })).is_err());
    let again = panels(&s);
    let export = widgets(panel(&again, "tools")).into_iter().find(|w| w["what"] == "export").unwrap().clone();
    assert_eq!(export["args"]["format"], "ply");
}

#[test]
fn with_nothing_open_the_panels_still_make_sense() {
    let s = Session::new();
    let all = panels(&s);
    assert!(widgets(panel(&all, "tools")).iter().all(|w| w["what"] != "export"), "nothing to export yet");
    assert!(widgets(panel(&all, "files")).iter().any(|w| w["label"] == "Choose a file"));
}
