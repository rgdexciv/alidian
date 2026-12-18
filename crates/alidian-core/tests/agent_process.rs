//! The project keeps a log of every step that changed it: when, who (the
//! user's name or the agent's) and what, with the command's arguments and
//! what Alidian said. It is saved with the project and printed in the report as
//! "How this was made". Views, layout and selection are not logged.

mod draw_common;

use alidian_core::analysis::Outcome;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

fn log(s: &Session) -> Vec<Value> {
    s.process_log().iter().map(|e| serde_json::to_value(e).unwrap()).collect()
}

fn add_distance(s: &mut Session) {
    s.run("measure.add", &json!({ "kind": "distance", "points": [at(0.0, 0.0, 0.0), at(3.0, 4.0, 0.0)] })).unwrap();
}

#[test]
fn edits_are_logged_views_are_not() {
    let mut s = open();
    for (id, args) in [("view.top", Value::Null), ("color.mode", json!({ "mode": "height" })), ("layout.show_measure", Value::Null), ("draw.select_none", Value::Null), ("units.set", json!({ "feet": true }))] {
        s.run(id, &args).unwrap();
    }
    assert!(log(&s).is_empty(), "nothing changed the project: {:?}", log(&s));
    add_distance(&mut s);
    let entries = log(&s);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["command"], "measure.add");
    assert!(entries[0]["args"].as_str().unwrap().contains("distance"));
    assert!(entries[0]["at"].is_u64());
}

#[test]
fn the_users_own_setup_is_not_logged() {
    let mut s = open();
    for (id, args) in [("agents.allow", json!({ "on": true })), ("keys.bind", json!({ "id": "view.fit", "chord": "Shift+F" })), ("ramp.save", json!({ "name": "Mine", "stops": [[0, [0, 0, 255]], [1, [255, 0, 0]]] })), ("who.set", json!({ "name": "Mia" })), ("settings.reset", Value::Null)] {
        s.run(id, &args).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
    assert!(log(&s).is_empty(), "{:?}", log(&s));
}

#[test]
fn a_refused_command_is_not_logged() {
    let mut s = open();
    assert!(s.run("measure.delete", &json!({ "id": 99 })).is_ok() || log(&s).is_empty());
    let before = log(&s).len();
    assert!(s.run("view.zoom", &json!({ "factor": -1 })).is_err());
    assert!(s.run("measure.add", &json!({ "kind": "area", "points": [] })).is_err());
    assert_eq!(log(&s).len(), before);
}

#[test]
fn the_log_says_who() {
    let mut s = open();
    add_distance(&mut s);
    assert_eq!(log(&s)[0]["who"], "Someone");
    assert_eq!(log(&s)[0]["agent"], false);
    s.run("who.set", &json!({ "name": "Mia" })).unwrap();
    add_distance(&mut s);
    assert_eq!(log(&s).last().unwrap()["who"], "Mia");
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    let reply = s.agent(&json!({ "tool": "run", "agent": "Claude Code", "args": { "id": "measure.add", "args": { "kind": "point", "points": [at(1.0, 1.0, 0.0)] } } }));
    assert_eq!(reply["ok"], true, "{reply}");
    let last = log(&s).last().unwrap().clone();
    assert_eq!(last["who"], "Claude Code");
    assert_eq!(last["agent"], true);
}

#[test]
fn things_made_by_clicks_are_logged_as_their_coordinates() {
    let mut s = open();
    s.run("measure.distance", &Value::Null).unwrap();
    click(&mut s, at(2.0, 2.0, 0.0));
    click(&mut s, at(5.0, 6.0, 0.0));
    draw_line(&mut s, &[at(1.0, 1.0, 0.0), at(6.0, 1.0, 0.0)]);
    let entries = log(&s);
    let commands: Vec<&str> = entries.iter().map(|e| e["command"].as_str().unwrap()).collect();
    assert_eq!(commands, ["measure.add", "draw.add"], "{entries:?}");
    let args: Value = serde_json::from_str(entries[0]["args"].as_str().unwrap()).unwrap();
    assert_eq!(args["kind"], "distance");
    assert_eq!(args["points"].as_array().unwrap().len(), 2);
    assert!(entries[0]["answer"].as_str().unwrap().contains("5.000 m"), "{}", entries[0]["answer"]);
    let drawn: Value = serde_json::from_str(entries[1]["args"].as_str().unwrap()).unwrap();
    assert_eq!(drawn["shape"]["kind"], "polyline");
}

#[test]
fn a_command_logs_once_however_it_is_carried_out() {
    let mut s = open();
    s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(1.0, 1.0, 0.0), at(5.0, 1.0, 0.0)] } })).unwrap();
    s.run("edit.undo", &Value::Null).unwrap();
    let commands: Vec<String> = log(&s).iter().map(|e| e["command"].as_str().unwrap().to_string()).collect();
    assert_eq!(commands, ["draw.add", "edit.undo"]);
}

#[test]
fn a_finished_analysis_is_logged_with_its_message_and_who_asked() {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    let scene = s.scenes().next().unwrap().0;
    let reply = s.agent(&json!({ "tool": "run", "agent": "agy", "args": { "id": "analysis.run", "args": { "scene": scene, "job": { "kind": "summary" } } } }));
    assert_eq!(reply["ok"], true, "{reply}");
    let job = s.take_analyses()[0].0;
    s.analysis_done(job, &serde_json::to_string(&Outcome { message: "441 points in 1 class.".into(), ..Outcome::default() }).unwrap()).unwrap();
    let entries = log(&s);
    assert_eq!(entries.len(), 2, "{entries:?}");
    assert_eq!(entries[0]["command"], "analysis.run");
    let done = &entries[1];
    assert_eq!(done["command"], "result: Points by class");
    assert_eq!(done["answer"], "441 points in 1 class.");
    assert_eq!(done["who"], "agy", "the result is the work of whoever asked for it");
    assert_eq!(done["agent"], true);
}

#[test]
fn the_log_is_saved_and_comes_back() {
    let mut s = open();
    add_distance(&mut s);
    s.run("who.set", &json!({ "name": "Mia" })).unwrap();
    let saved = s.project_json();
    let mut t = open();
    t.project_load(&saved, false).unwrap();
    assert_eq!(log(&t), log(&s));
    // A damaged entry is left out, the rest kept.
    let mut file: Value = serde_json::from_str(&saved).unwrap();
    file["process"].as_array_mut().unwrap().push(json!({ "at": "yesterday" }));
    let mut u = open();
    u.project_load(&file.to_string(), false).unwrap();
    assert_eq!(log(&u).len(), log(&s).len());
}

#[test]
fn the_log_keeps_the_newest_2000() {
    let mut s = open();
    for _ in 0..2_050 {
        add_distance(&mut s);
    }
    assert_eq!(log(&s).len(), 2_000);
    let saved: Value = serde_json::from_str(&s.project_json()).unwrap();
    assert_eq!(saved["process"].as_array().unwrap().len(), 2_000);
}

#[test]
fn long_arguments_are_cut_to_400_characters() {
    let mut s = open();
    let path: Vec<[f64; 3]> = (0..200).map(|i| at(f64::from(i) * 0.05, 0.0, 0.0)).collect();
    s.run("measure.add", &json!({ "kind": "path", "points": path })).unwrap();
    let args = log(&s)[0]["args"].as_str().unwrap().to_string();
    assert!(args.chars().count() <= 400, "{}", args.len());
    assert!(args.ends_with('…'));
}

#[test]
fn the_report_says_how_it_was_made() {
    let mut s = open();
    s.run("measure.add", &json!({ "kind": "point", "points": [at(1.0, 1.0, 0.0)], "name": "<b>Peg</b>" })).unwrap();
    let html = s.report_html("2026-12-17", None);
    let at = html.find("How this was made").expect("the report has the section");
    let section = &html[at..];
    assert!(section.contains("measure.add"));
    assert!(section.contains("&lt;b&gt;Peg&lt;/b&gt;"), "names are escaped");
    assert!(!section.contains("<b>Peg"));
    // An empty log says so.
    let empty = open().report_html("2026-12-17", None);
    assert!(empty.contains("How this was made") && empty.contains("No step has changed the project yet."));
}
