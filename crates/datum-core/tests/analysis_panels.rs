//! The Survey panel's tools, which say what they need, and the Results
//! panel, which shows each result with its tables and actions.

use datum_core::io::MemSource;
use datum_core::octree::{self, BuildOpts};
use datum_core::session::Session;
use serde_json::{json, Value};

fn cloud(s: &mut Session, name: &str) -> u32 {
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    s.scene_open(name, built.tree)
}

fn panel(s: &Session, id: &str) -> Value {
    let all: Value = serde_json::from_str(&s.snapshot("panels")).unwrap();
    all.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["widgets"].clone()
}

/// Every text in a panel, depth first.
fn texts(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for key in ["text", "label", "title"] {
                if let Some(t) = m.get(key).and_then(Value::as_str) {
                    out.push(t.to_string());
                }
            }
            m.values().for_each(|x| texts(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
        _ => {}
    }
}

fn says(s: &Session, id: &str, what: &str) -> bool {
    let mut all = Vec::new();
    texts(&panel(s, id), &mut all);
    all.iter().any(|t| t.contains(what))
}

/// The run of the button labelled `label` in a panel.
fn button(v: &Value, label: &str) -> Option<Value> {
    match v {
        Value::Object(m) if m.get("w").and_then(Value::as_str) == Some("button") && m.get("label").and_then(Value::as_str) == Some(label) => m.get("run").cloned(),
        Value::Object(m) => m.values().find_map(|x| button(x, label)),
        Value::Array(a) => a.iter().find_map(|x| button(x, label)),
        _ => None,
    }
}

#[test]
fn the_survey_panel_says_what_each_tool_needs() {
    let mut s = Session::new();
    assert!(says(&s, "survey", "Open a cloud to survey"));
    let a = cloud(&mut s, "a.las");
    assert!(says(&s, "survey", "Needs a second cloud"));
    assert!(says(&s, "survey", "Needs three marked control points"));
    // A setting typed in is the one the tool runs with, kept in its range.
    s.run("survey.set", &json!({ "key": "denoise.k", "value": 12 })).unwrap();
    s.run("survey.set", &json!({ "key": "classify.window", "value": "9000" })).unwrap();
    let survey = panel(&s, "survey");
    assert_eq!(button(&survey, "Denoise").unwrap()["args"]["job"]["k"], 12);
    assert_eq!(button(&survey, "Classify").unwrap()["args"]["job"]["window"], 500.0);
    assert!(s.run("survey.set", &json!({ "key": "denoise.k", "value": "lots" })).is_err());
    let b = cloud(&mut s, "b.las");
    let register = button(&panel(&s, "survey"), "Register").unwrap();
    assert_eq!(register["args"], json!({ "moving": a, "fixed": b, "voxel": 0.5 }));
    // A busy cloud's tools wait.
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "summary" } })).unwrap();
    assert!(says(&s, "survey", "busy with Points by class"));
    assert!(says(&s, "results", "Points by class on a.las"), "running analyses show in Results");
}

#[test]
fn results_show_their_message_tables_and_actions() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    assert!(says(&s, "results", "Results of the Survey tools show here"));
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    s.analysis_progress(job, 0.5);
    let outcome = json!({
        "message": "Counted.",
        "undo": 3,
        "tables": [{ "title": "Points by class", "columns": ["Class", "Points"], "rows": [["=HYPERLINK(1)", "400"], ["Ground, flat", "-5"]] }]
    });
    s.analysis_done(job, &outcome.to_string()).unwrap();
    let results = panel(&s, "results");
    assert!(says(&s, "results", "Counted."));
    assert!(button(&results, "Undo").is_some());
    assert!(button(&results, "Apply").is_none(), "no move to apply");
    let csv = s.result_csv(1).unwrap();
    assert_eq!(csv, "Points by class\nClass,Points\n'=HYPERLINK(1),400\n\"Ground, flat\",-5\n\n");
    s.run("analysis.remove", &json!({ "result": 1 })).unwrap();
    assert!(says(&s, "results", "Results of the Survey tools show here"));
    assert!(s.run("analysis.remove", &json!({ "result": 1 })).is_err());
    // A number is never given twice, even after a removal.
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "summary" } })).unwrap();
    let again = s.take_analyses()[0].0;
    s.analysis_done(again, &json!({ "message": "Counted again." }).to_string()).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert_eq!(topic["results"][0]["id"], 2);
}

#[test]
fn the_terrain_tools_say_what_they_need() {
    use datum_core::analysis::{Grid, NamedGrid, Outcome};
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    s.run("survey.block", &json!({ "block": "terrain" })).unwrap();
    assert!(says(&s, "survey", "Needs ground points"), "the cloud has no classes yet");
    assert!(says(&s, "survey", "Needs a DTM"), "contours need a grid");
    assert!(button(&panel(&s, "survey"), "Make contours").is_none());
    // A DTM made: contours and breaklines offer it.
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let mut g = Grid::new([0.0, 0.0], [10.0, 10.0], 1.0).unwrap();
    g.set(0, 0, 1.0);
    let outcome = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    s.run("survey.set", &json!({ "key": "contours.minor", "value": 0.5 })).unwrap();
    let survey = panel(&s, "survey");
    assert_eq!(button(&survey, "Make contours").unwrap()["args"], json!({ "result": 1, "grid": 0, "minor": 0.5, "major": 5.0 }));
    assert_eq!(button(&survey, "Trace breaklines").unwrap()["args"]["result"], 1);
    assert_eq!(button(&survey, "Make DTM").unwrap()["args"]["cell"], 1.0);
    assert!(button(&survey, "Draw a breakline").is_some());
}
