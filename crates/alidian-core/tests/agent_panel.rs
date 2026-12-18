//! The Agents panel: the switch, how much agents may do, who is connected,
//! Stop and Resume, the steps agents took, the recipes, and how to connect.
//! While an agent is connected the status line says so, with its last step.

mod draw_common;

use alidian_core::layout::{Dock, PANELS};
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

fn agents(s: &Session) -> Value {
    panel(s, "agents")
}

fn texts(p: &Value) -> String {
    fn walk(v: &Value, out: &mut String) {
        if let Some(t) = v.get("text").and_then(Value::as_str) {
            out.push_str(t);
            out.push('\n');
        }
        for key in ["widgets", "items"] {
            for w in v.get(key).and_then(Value::as_array).into_iter().flatten() {
                walk(w, out);
            }
        }
    }
    let mut out = String::new();
    walk(p, &mut out);
    out
}

#[test]
fn the_panel_is_listed_and_docked() {
    assert!(PANELS.contains(&"agents"));
    assert!(Dock::default().panels().iter().any(|p| p == "agents"), "the default layout has it");
    let mut s = Session::new();
    s.run("layout.show_agents", &Value::Null).unwrap();
}

#[test]
fn the_panel_shows_the_switch_level_and_steps() {
    let mut s = open();
    let p = agents(&s);
    let switch = widget(&p, "Allow agents").expect("the switch");
    assert_eq!(switch["on"], false);
    assert!(texts(&p).contains("Agents are off"));
    press(&mut s, &switch, None).unwrap();
    assert!(s.settings().agents.allow);
    // The level: three choices, Work picked for a new user.
    let level = widget(&agents(&s), "Agents may").expect("the level choice");
    let picked: Vec<&str> = level["options"].as_array().unwrap().iter().filter(|o| o["on"] == true).map(|o| o["label"].as_str().unwrap()).collect();
    assert_eq!(picked, ["Work"]);
    let full = level["options"].as_array().unwrap().iter().find(|o| o["label"] == "Full control").unwrap().clone();
    s.run(full["run"]["id"].as_str().unwrap(), &full["run"]["args"]).unwrap();
    assert_eq!(serde_json::to_value(s.settings().agents.level).unwrap(), "full");
    // Steps show newest first, with who and what, and failures stand out.
    s.agent(&json!({ "tool": "run", "agent": "Claude Code", "args": { "id": "view.top" } }));
    s.agent(&json!({ "tool": "run", "agent": "Claude Code", "args": { "id": "view.zoom", "args": { "factor": -1 } } }));
    let p = agents(&s);
    let all = texts(&p);
    let (first, second) = (all.find("view.zoom").unwrap(), all.find("view.top").unwrap());
    assert!(first < second, "newest first:\n{all}");
    assert!(all.contains("Claude Code"));
    let bad = p["widgets"].to_string();
    assert!(bad.contains("\"tone\":\"bad\""), "a refused step is shown as one");
    let clear = widget(&p, "Clear the list").expect("a way to clear the steps");
    press(&mut s, &clear, None).unwrap();
    assert!(!texts(&agents(&s)).contains("view.zoom"));
}

#[test]
fn stop_and_resume_buttons_swap() {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    let stop = widget(&agents(&s), "Stop every agent").expect("Stop");
    press(&mut s, &stop, None).unwrap();
    let p = agents(&s);
    assert!(widget(&p, "Stop every agent").is_none());
    assert!(texts(&p).contains("Stopped"));
    let resume = widget(&p, "Resume").expect("Resume");
    press(&mut s, &resume, None).unwrap();
    assert!(widget(&agents(&s), "Stop every agent").is_some());
}

#[test]
fn the_recipes_are_listed_with_run_and_delete() {
    let mut s = open();
    s.run("recipe.save", &json!({ "recipe": { "name": "Mine", "about": "Mine to keep.", "steps": [{ "run": "view.top" }] } })).unwrap();
    let p = agents(&s);
    let topo = widget(&p, "Topo survey").expect("a card for each recipe");
    let labels: Vec<&str> = topo["items"].as_array().unwrap().iter().filter_map(|w| w["label"].as_str()).collect();
    assert!(labels.contains(&"Run") && !labels.contains(&"Delete"), "built-in recipes run, not delete: {labels:?}");
    let mine = widget(&p, "Mine").unwrap();
    let delete = mine["items"].as_array().unwrap().iter().find(|w| w["label"] == "Delete").expect("kept recipes can be deleted").clone();
    // A recipe that needs values says so instead of offering Run.
    let volumes = widget(&p, "Volumes against a level").unwrap();
    assert!(volumes.to_string().contains("level"));
    assert!(!volumes["items"].as_array().unwrap().iter().any(|w| w["label"] == "Run"));
    let run = topo["items"].as_array().unwrap().iter().find(|w| w["label"] == "Run").unwrap().clone();
    press(&mut s, &run, None).unwrap();
    assert!(texts(&agents(&s)).contains("Running Topo survey"));
    let cancel = widget(&agents(&s), "Cancel the recipe").expect("a running recipe can be cancelled");
    press(&mut s, &cancel, None).unwrap();
    press(&mut s, &delete, None).unwrap();
    assert!(widget(&agents(&s), "Mine").is_none());
}

#[test]
fn recording_shows_its_state() {
    let mut s = open();
    let record = widget(&agents(&s), "Record a recipe").expect("a way to record");
    press(&mut s, &record, None).unwrap();
    s.run("measure.add", &json!({ "kind": "point", "points": [at(1.0, 1.0, 0.0)] })).unwrap();
    let p = agents(&s);
    assert!(texts(&p).contains("Recording: 1 step"), "{}", texts(&p));
    let keep = widget(&p, "Keep as").expect("a field to name it");
    press(&mut s, &keep, Some(json!("Peg out"))).unwrap();
    assert!(s.settings().agents.recipes.iter().any(|r| r.name == "Peg out"));
    assert!(widget(&agents(&s), "Record a recipe").is_some());
}

#[test]
fn how_to_connect_names_the_commands() {
    let s = open();
    let all = texts(&agents(&s));
    for words in ["alidian-mcp install", "claude mcp add alidian -- alidian-mcp", "agy mcp add alidian alidian-mcp", "47130", "Alidian folder"] {
        assert!(all.contains(words), "\"{words}\" is said:\n{all}");
    }
}

#[test]
fn the_status_line_names_a_connected_agent_and_its_last_step() {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    let status = |s: &Session| serde_json::from_str::<Value>(&s.snapshot("status")).unwrap()["work"].as_str().unwrap().to_string();
    assert!(!status(&s).contains("Agent"));
    s.agent_connected(vec!["Claude Code".into()]);
    assert!(status(&s).contains("Agent connected: Claude Code"), "{}", status(&s));
    s.agent(&json!({ "tool": "run", "agent": "Claude Code", "args": { "id": "view.top" } }));
    assert!(status(&s).contains("run view.top"), "{}", status(&s));
    assert!(texts(&agents(&s)).contains("Connected: Claude Code"));
    s.agent_connected(Vec::new());
    assert!(!status(&s).contains("Agent"));
}

#[test]
fn an_old_saved_layout_still_loads() {
    // A layout saved before the Agents panel: its 19 panels, and no agents.
    let old = Dock::default().panels().into_iter().filter(|p| p != "agents").collect::<Vec<_>>();
    let mut s = Session::new();
    let mut settings = s.settings();
    settings.dock = serde_json::from_value(json!({ "root": { "kind": "split", "dir": "row", "ratio": 0.2, "a": { "kind": "tabs", "panels": old, "active": 0 }, "b": { "kind": "view" } } })).unwrap();
    s.apply_settings(settings);
    assert_eq!(s.settings().dock.panels().len(), 19, "the old layout is kept as it was");
    assert!(!s.settings().dock.panels().iter().any(|p| p == "agents"));
    s.run("layout.show_agents", &Value::Null).unwrap();
    assert!(s.settings().dock.panels().iter().any(|p| p == "agents"));
}

#[test]
fn the_panel_links_the_downloads() {
    let s = Session::new();
    let p = agents(&s);
    fn actions(v: &Value, out: &mut Vec<Value>) {
        if v.get("w").and_then(Value::as_str) == Some("action") {
            out.push(v.clone());
        }
        for key in ["widgets", "items"] {
            for w in v.get(key).and_then(Value::as_array).into_iter().flatten() {
                actions(w, out);
            }
        }
    }
    let mut found = Vec::new();
    actions(&p, &mut found);
    let downloads: Vec<&Value> = found.iter().filter(|a| a["what"] == "download").collect();
    let paths: Vec<&str> = downloads.iter().filter_map(|a| a["args"]["path"].as_str()).collect();
    assert_eq!(paths, ["/downloads/alidian-mcp-windows-x64.exe", "/downloads/alidian-mcp-linux-x64"], "{p}");
    assert!(downloads.iter().all(|a| a["label"].as_str().is_some_and(|l| l.starts_with("Download for "))));
}
