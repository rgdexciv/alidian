//! What the final review of the agents block found, each pinned: a large
//! project can be restored; coordinates a project file could not hold are
//! refused; Stop is a gate the page asks and it drops agents' queued work;
//! an agent replacing a recipe the user kept needs Full control, and may
//! close a cloud it opened itself; a call too large is refused before it is
//! read; misspelt query names are refused; the project's revision differs
//! between visits.

mod draw_common;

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

fn small_tree() -> alidian_core::octree::Octree {
    let points = (0..500).map(|i| [CORNER[0] + f64::from(i % 25), CORNER[1] + f64::from(i / 25), CORNER[2]]).collect();
    let mut src = alidian_core::io::MemSource::new(points);
    alidian_core::octree::build(&mut src, &alidian_core::octree::BuildOpts::default(), &mut |_| {}).unwrap().tree
}

fn refused(reply: Value) -> String {
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"].as_str().unwrap().to_string()
}

#[test]
fn a_checkpoint_larger_than_the_argument_limit_is_restored() {
    let mut s = allowed("full");
    s.run("measure.add", &json!({ "kind": "distance", "points": [at(8.0, 8.0, 0.0), at(12.0, 8.0, 0.0)] })).unwrap();
    let cp = ok(call(&mut s, "checkpoint", json!({})));
    let project = cp["project"].as_str().unwrap();
    // The same project, made larger than 8 MB by white space JSON allows.
    let big = format!("{}{}", project, " ".repeat(10 << 20));
    s.run("measure.delete", &json!({ "id": 1 })).unwrap();
    ok(call(&mut s, "restore", json!({ "project": big, "clips": cp["clips"] })));
    let measure: Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    assert_eq!(measure["items"].as_array().unwrap().len(), 1);
    // Other tools keep the 8 MB limit.
    let pad = "x".repeat(9 << 20);
    assert!(refused(call(&mut s, "read", json!({ "topic": "scene", "pad": pad }))).contains("too large"));
}

#[test]
fn coordinates_a_project_file_cannot_hold_are_refused() {
    let mut s = allowed("work");
    for (id, args) in [
        ("measure.add", json!({ "kind": "distance", "points": [[0.0, 0.0, 0.0], [4.6e9, 0.0, 0.0]] })),
        ("draw.add", json!({ "shape": { "kind": "polyline", "points": [[0.0, 0.0, 0.0], [0.0, -2e9, 0.0]] } })),
        ("draw.add", json!({ "shape": { "kind": "cuboid", "center": [3e9, 0.0, 0.0], "size": [1.0, 1.0, 1.0] } })),
    ] {
        let why = refused(call(&mut s, "run", json!({ "id": id, "args": args })));
        assert!(why.contains("1,000,000,000") || why.contains("too far"), "{id}: {why}");
    }
    // Nothing was added, and the project still loads.
    let cp = ok(call(&mut s, "checkpoint", json!({})));
    let mut again = allowed("full");
    ok(call(&mut again, "restore", json!({ "project": cp["project"], "clips": cp["clips"] })));
}

#[test]
fn stop_is_a_gate_the_page_asks_and_drops_agents_queued_work() {
    let mut s = allowed("work");
    assert_eq!(s.agent_gate(), "");
    ok(call(&mut s, "run", json!({ "id": "analysis.run", "args": { "job": { "kind": "summary" } } })));
    let busy: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert!(!busy["running"].as_array().unwrap().is_empty(), "{busy}");
    s.run("agents.stop", &Value::Null).unwrap();
    assert!(s.agent_gate().contains("Stopped"));
    let idle: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert!(idle["running"].as_array().unwrap().is_empty(), "an agent's queued analysis is dropped: {idle}");
    assert!(s.take_analyses().is_empty(), "nothing is handed to a worker");
    s.run("agents.resume", &Value::Null).unwrap();
    assert_eq!(s.agent_gate(), "");
    s.run("agents.allow", &json!({ "on": false })).unwrap();
    assert!(s.agent_gate().contains("Allow agents"));
}

#[test]
fn replacing_a_recipe_the_user_kept_needs_full_control() {
    let mut s = allowed("work");
    let recipe = |name: &str| json!({ "recipe": { "name": name, "steps": [{ "run": "analysis.run", "args": { "job": { "kind": "summary" } } }] } });
    s.run("recipe.save", &recipe("My survey")).unwrap();
    let why = refused(call(&mut s, "run", json!({ "id": "recipe.save", "args": recipe("my survey") })));
    assert!(why.contains("Full control"), "{why}");
    ok(call(&mut s, "run", json!({ "id": "recipe.save", "args": recipe("Agent's own") })));
    // Recording over a kept name: the same.
    s.run("recipe.record", &Value::Null).unwrap();
    s.run("measure.add", &json!({ "kind": "distance", "points": [at(8.0, 8.0, 0.0), at(12.0, 8.0, 0.0)] })).unwrap();
    assert!(refused(call(&mut s, "run", json!({ "id": "recipe.record_stop", "args": { "name": "My survey" } }))).contains("Full control"));
    let mut full = allowed("full");
    full.run("recipe.save", &recipe("My survey")).unwrap();
    ok(call(&mut full, "run", json!({ "id": "recipe.save", "args": recipe("My survey") })));
}

#[test]
fn an_agent_may_close_a_cloud_it_opened() {
    let mut s = allowed("work");
    // The user's cloud: closing it needs Full control.
    assert!(refused(call(&mut s, "run", json!({ "id": "scene.close", "args": { "id": 0 } }))).contains("Full control"));
    // A cloud the agent opened: the page reads it and says which opening it came from.
    let step = ok(call(&mut s, "open", json!({ "files": [{ "name": "Site.LAS", "size": 10 }] })))["step"].as_u64().unwrap();
    let id = s.scene_open("Site.LAS", small_tree());
    s.agent_opened(step, id);
    ok(call(&mut s, "run", json!({ "id": "scene.close", "args": { "id": id } })));
    // The user's own file of the same name, in the same slot: not the agent's.
    let mine = s.scene_open("Site.LAS", small_tree());
    assert_eq!(mine, id);
    assert!(refused(call(&mut s, "run", json!({ "id": "scene.close", "args": { "id": mine } }))).contains("Full control"));
    // An opening that failed, or one made before Stop, gives nothing.
    let failed = ok(call(&mut s, "open", json!({ "files": [{ "name": "b.las", "size": 10 }] })))["step"].as_u64().unwrap();
    s.agent_done(failed, false, "The file could not be read.");
    let b = s.scene_open("b.las", small_tree());
    s.agent_opened(failed, b);
    assert!(refused(call(&mut s, "run", json!({ "id": "scene.close", "args": { "id": b } }))).contains("Full control"));
    let before_stop = ok(call(&mut s, "open", json!({ "files": [{ "name": "c.las", "size": 10 }] })))["step"].as_u64().unwrap();
    s.run("agents.stop", &Value::Null).unwrap();
    s.run("agents.resume", &Value::Null).unwrap();
    let c = s.scene_open("c.las", small_tree());
    s.agent_opened(before_stop, c);
    assert!(refused(call(&mut s, "run", json!({ "id": "scene.close", "args": { "id": c } }))).contains("Full control"));
    // A step that never was an opening gives nothing either.
    s.agent_opened(9_999, c);
    assert!(refused(call(&mut s, "run", json!({ "id": "scene.close", "args": { "id": c } }))).contains("Full control"));
}

#[test]
fn a_call_too_large_is_refused_before_it_is_read() {
    let mut s = allowed("work");
    // Not JSON at all: refused by its size, not by reading it.
    let huge = "[".repeat(70 << 20);
    let reply: Value = serde_json::from_str(&s.agent_call("read", &huge, "Test agent")).unwrap();
    assert!(refused(reply).contains("too large"));
    let pad = "x".repeat(9 << 20);
    let reply: Value = serde_json::from_str(&s.agent_call("read", &json!({ "topic": "scene", "pad": pad }).to_string(), "Test agent")).unwrap();
    assert!(refused(reply).contains("too large"));
    let reply: Value = serde_json::from_str(&s.agent_call("read", r#"{"topic": "scene"}"#, "Test agent")).unwrap();
    ok(reply);
}

#[test]
fn a_misspelt_query_name_is_refused() {
    let mut s = allowed("look");
    let why = refused(call(&mut s, "run", json!({ "id": "query.ask", "args": { "ask": { "query": "height", "at": [CORNER[0] + 5.0, CORNER[1] + 5.0], "radus": 5 } } })));
    assert!(why.contains("radus"), "{why}");
    ok(call(&mut s, "run", json!({ "id": "query.ask", "args": { "ask": { "query": "height", "at": [CORNER[0] + 5.0, CORNER[1] + 5.0], "radius": 5 } } })));
}

#[test]
fn the_revision_differs_between_visits() {
    let mut a = Session::new();
    let mut b = Session::new();
    a.set_epoch(1_797_000_000_000.0);
    b.set_epoch(1_797_000_500_000.0);
    assert_ne!(a.project_rev(), b.project_rev(), "two visits with the same edits must not share a revision");
}
