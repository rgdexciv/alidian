//! Agents reach the engine through one entry. It refuses everything until
//! the user allows agents, holds each call to the level the user chose and
//! to the command's own documentation, stops at the user's Stop, and lists
//! every step for the user to see.

mod draw_common;

use alidian_core::session::Session;
use alidian_core::settings::Settings;
use draw_common::*;
use serde_json::{json, Value};

fn call(s: &mut Session, tool: &str, args: Value) -> Value {
    s.agent(&json!({ "tool": tool, "args": args, "agent": "Test agent" }))
}

fn ok(reply: &Value) -> &Value {
    assert_eq!(reply["ok"], true, "the call worked: {reply}");
    &reply["value"]
}

fn refused(reply: &Value) -> String {
    assert_eq!(reply["ok"], false, "the call was refused: {reply}");
    reply["error"].as_str().unwrap().to_string()
}

fn allowed(level: &str) -> Session {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.run("agents.level", &json!({ "level": level })).unwrap();
    s
}

fn topic(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("agents")).unwrap()
}

#[test]
fn calls_are_refused_until_agents_are_allowed() {
    let mut s = open();
    for tool in ["state", "commands", "read", "run"] {
        let why = refused(&call(&mut s, tool, json!({})));
        assert!(why.contains("Allow agents"), "{why}");
    }
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    let state = call(&mut s, "state", json!({}));
    let v = ok(&state);
    assert_eq!(v["level"], "work", "a new user starts agents at Work");
    assert_eq!(v["clouds"].as_array().unwrap().len(), 1);
    assert!(v["version"].is_string());
    assert!(state["rev"].is_u64(), "every reply carries the project's revision");
    s.run("agents.allow", &json!({ "on": false })).unwrap();
    assert!(refused(&call(&mut s, "state", json!({}))).contains("Allow agents"));
}

#[test]
fn each_level_allows_what_it_must() {
    let add = json!({ "id": "measure.add", "args": { "kind": "distance", "points": [at(0.0, 0.0, 0.0), at(1.0, 0.0, 0.0)] } });
    let clear = json!({ "id": "measure.clear" });
    let view = json!({ "id": "view.top" });

    let mut s = allowed("look");
    ok(&call(&mut s, "state", json!({})));
    ok(&call(&mut s, "commands", json!({ "search": "dtm" })));
    ok(&call(&mut s, "read", json!({ "topic": "measure" })));
    ok(&call(&mut s, "run", view.clone()));
    let why = refused(&call(&mut s, "run", add.clone()));
    assert!(why.contains("Look only") && why.contains("Agents panel"), "says the level and where to change it: {why}");

    let mut s = allowed("work");
    ok(&call(&mut s, "run", add.clone()));
    ok(&call(&mut s, "run", view.clone()));
    let why = refused(&call(&mut s, "run", clear.clone()));
    assert!(why.contains("Full control"), "{why}");
    assert_eq!(s.measures().len(), 1);

    let mut s = allowed("full");
    ok(&call(&mut s, "run", add));
    ok(&call(&mut s, "run", clear));
    assert!(s.measures().is_empty());
}

#[test]
fn agents_cannot_change_what_agents_may_do() {
    let mut s = allowed("full");
    for id in ["agents.level", "agents.allow", "agents.resume", "agents.stop", "agents.clear"] {
        let why = refused(&call(&mut s, "run", json!({ "id": id, "args": { "level": "full", "on": true } })));
        assert!(why.contains("only the user"), "{id}: {why}");
    }
    // The command list's Enter would run whatever is picked, past the level: agents run commands themselves.
    s.run("palette.open", &Value::Null).unwrap();
    assert!(refused(&call(&mut s, "run", json!({ "id": "palette.run" }))).contains("run the command itself"));
}

#[test]
fn stop_refuses_until_resume() {
    let mut s = allowed("full");
    s.run("agents.stop", &Value::Null).unwrap();
    for tool in ["commands", "read", "run", "pointer", "key"] {
        let why = refused(&call(&mut s, tool, json!({ "id": "view.top", "topic": "scene" })));
        assert!(why.contains("Stopped") && why.contains("Resume"), "{tool}: {why}");
    }
    let state = call(&mut s, "state", json!({}));
    assert_eq!(ok(&state)["stopped"], true, "state still answers, and says so");
    assert_eq!(topic(&s)["stopped"], true);
    s.run("agents.resume", &Value::Null).unwrap();
    ok(&call(&mut s, "run", json!({ "id": "view.top" })));
}

#[test]
fn strict_arguments_apply_to_agents_only() {
    let mut s = allowed("work");
    let why = refused(&call(&mut s, "run", json!({ "id": "view.zoom", "args": { "factr": 2 } })));
    assert!(why.contains("\"factr\"") && why.contains("\"factor\""), "{why}");
    let why = refused(&call(&mut s, "run", json!({ "id": "no.such" })));
    assert!(why.contains("no command"), "{why}");
    // The page's own calls are as they were: an unknown name is left aside.
    assert!(s.run("view.zoom", &json!({ "factr": 2, "factor": 0.5 })).is_ok());
    // A command's answer and what it said come back.
    let reply = call(&mut s, "run", json!({ "id": "measure.add", "args": { "kind": "distance", "points": [at(0.0, 0.0, 0.0), at(3.0, 4.0, 0.0)] } }));
    assert!(ok(&reply)["value"]["id"].is_u64());
    let reply = call(&mut s, "run", json!({ "id": "view.zoom", "args": { "factor": 0 } }));
    assert!(refused(&reply).contains("above zero"));
}

#[test]
fn steps_are_listed() {
    let mut s = allowed("work");
    call(&mut s, "state", json!({}));
    call(&mut s, "read", json!({ "topic": "scene" }));
    call(&mut s, "run", json!({ "id": "view.top" }));
    call(&mut s, "run", json!({ "id": "measure.clear" }));
    let steps = topic(&s)["steps"].as_array().unwrap().clone();
    assert_eq!(steps.len(), 2, "reads are not steps; runs are, refused or not");
    let (last, first) = (&steps[0], &steps[1]);
    assert_eq!(first["agent"], "Test agent");
    assert_eq!(first["tool"], "run");
    assert!(first["what"].as_str().unwrap().contains("view.top"));
    assert_eq!(first["ok"], true);
    assert_eq!(last["ok"], false);
    assert!(last["answer"].as_str().unwrap().contains("Full control"));
    assert!(last["at"].is_u64());
    for _ in 0..250 {
        call(&mut s, "run", json!({ "id": "view.top" }));
    }
    assert_eq!(topic(&s)["steps"].as_array().unwrap().len(), 200, "the newest 200 are kept");
    s.run("agents.clear", &Value::Null).unwrap();
    assert!(topic(&s)["steps"].as_array().unwrap().is_empty());
}

#[test]
fn a_pointer_click_at_world_coordinates_measures() {
    let mut s = allowed("work");
    ok(&call(&mut s, "run", json!({ "id": "measure.distance" })));
    ok(&call(&mut s, "pointer", json!({ "action": "click", "at": { "world": at(2.0, 2.0, 0.0) } })));
    ok(&call(&mut s, "pointer", json!({ "action": "click", "at": { "world": at(5.0, 6.0, 0.0) } })));
    assert_eq!(s.measures().len(), 1);
    let m: Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    assert_eq!(m["items"][0]["values"][0]["text"], "5.000 m");
    // Screen pixels work too, and a place out of view is refused with what to do.
    let (x, y) = on_screen(&s, at(10.0, 10.0, 0.0));
    ok(&call(&mut s, "pointer", json!({ "action": "move", "at": { "x": x, "y": y } })));
    let why = refused(&call(&mut s, "pointer", json!({ "action": "click", "at": { "world": at(5000.0, 0.0, 0.0) } })));
    assert!(why.contains("view.frame"), "{why}");
    assert!(refused(&call(&mut s, "pointer", json!({ "action": "wave", "at": { "x": 1, "y": 1 } }))).contains("click"));
    // A drag turns the view and adds nothing.
    let before = s.camera.clone();
    ok(&call(&mut s, "run", json!({ "id": "tool.select" })));
    ok(&call(&mut s, "pointer", json!({ "action": "drag", "at": { "x": 600, "y": 400 }, "to": { "x": 700, "y": 400 } })));
    assert_ne!(s.camera.yaw, before.yaw);
    assert_eq!(s.measures().len(), 1);
    // Look only may not click.
    let mut look = allowed("look");
    assert!(refused(&call(&mut look, "pointer", json!({ "action": "click", "at": { "x": 600, "y": 400 } }))).contains("Look only"));
}

#[test]
fn a_key_runs_what_the_users_key_would() {
    let mut s = allowed("work");
    s.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(1.0, 1.0, 0.0), at(5.0, 1.0, 0.0)] } })).unwrap();
    ok(&call(&mut s, "key", json!({ "chord": "Ctrl+Z" })));
    assert!(objects(&s).is_empty(), "Ctrl+Z undid the line");
    ok(&call(&mut s, "key", json!({ "chord": "Ctrl+Shift+Z" })));
    assert_eq!(objects(&s).len(), 1);
    // A key bound to something that destroys needs Full control.
    s.run("draw.select_all", &Value::Null).unwrap();
    assert!(refused(&call(&mut s, "key", json!({ "chord": "Delete" }))).contains("Full control"));
    assert_eq!(objects(&s).len(), 1);
    let mut full = allowed("full");
    full.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [at(1.0, 1.0, 0.0), at(5.0, 1.0, 0.0)] } })).unwrap();
    ok(&call(&mut full, "key", json!({ "chord": "Delete" })));
    assert!(objects(&full).is_empty());
    assert!(refused(&call(&mut s, "key", json!({ "chord": "Ctrl+" }))).contains("chord"));
}

#[test]
fn huge_or_deep_arguments_are_refused() {
    let mut s = allowed("full");
    let mut deep = json!(1);
    for _ in 0..100 {
        deep = json!([deep]);
    }
    assert!(refused(&call(&mut s, "run", json!({ "id": "view.top", "args": { "x": deep } }))).contains("deep"));
    let big = "x".repeat(9 << 20);
    assert!(refused(&call(&mut s, "run", json!({ "id": "measure.rename", "args": { "id": 1, "name": big } }))).contains("large"));
    assert!(refused(&s.agent(&json!("hello"))).contains("tool"));
    assert!(refused(&s.agent(&json!({ "tool": "fly" }))).contains("state"), "an unknown tool lists the tools");
}

#[test]
fn the_agents_topic_says_who_is_connected() {
    let mut s = allowed("work");
    s.agent_connected(vec!["Claude Code".into(), "agy".into()]);
    let t = topic(&s);
    assert_eq!(t["connected"], json!(["Claude Code", "agy"]));
    assert_eq!(t["allow"], true);
    assert_eq!(t["level"], "work");
    assert_eq!(t["port"], 47130);
    s.agent_page(true);
    assert_eq!(ok(&call(&mut s, "state", json!({})))["hidden"], true);
    // A step the page carried out is finished by the page.
    let step = s.agent_step("Claude Code", "look", "look at the view");
    s.agent_done(step, false, "The view could not be read.");
    let first = &topic(&s)["steps"][0];
    assert_eq!(first["ok"], false);
    assert_eq!(first["answer"], "The view could not be read.");
    s.agent_connected(Vec::new());
    assert_eq!(topic(&s)["connected"], json!([]));
}

#[test]
fn settings_keep_allow_level_and_port() {
    let mut s = Session::new();
    assert!(!s.settings().agents.allow, "agents are off until the user allows them");
    s.run("agents.allow", &json!({ "on": true, "port": 48000 })).unwrap();
    s.run("agents.level", &json!({ "level": "full" })).unwrap();
    assert!(s.run("agents.level", &json!({ "level": "god" })).is_err());
    assert!(s.run("agents.allow", &json!({ "port": 80 })).is_err(), "ports below 1024 are refused");
    let text = serde_json::to_string(&s.settings()).unwrap();
    let mut t = Session::new();
    t.apply_settings(Settings::from_json(&text));
    assert!(t.settings().agents.allow);
    assert_eq!(t.settings().agents.port, 48000);
    assert_eq!(serde_json::to_value(t.settings().agents.level).unwrap(), "full");
    // A damaged port is put back to the default.
    let mut bad: Value = serde_json::from_str(&text).unwrap();
    bad["agents"]["port"] = json!(5);
    assert_eq!(Settings::from_json(&bad.to_string()).sanitized().agents.port, 47130);
}
