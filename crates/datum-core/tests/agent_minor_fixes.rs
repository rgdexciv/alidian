//! The agents block's deferred minors, each pinned: a recipe too large to
//! keep in the settings is refused; an agent at Look changes no setting the
//! user keeps and never discards the user's recording or recipe run.

mod draw_common;

use draw_common::*;
use serde_json::{json, Value};

fn allowed(level: &str) -> datum_core::session::Session {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.run("agents.level", &json!({ "level": level })).unwrap();
    s
}

fn call(s: &mut datum_core::session::Session, tool: &str, args: Value) -> Value {
    s.agent(&json!({ "tool": tool, "args": args, "agent": "Test agent" }))
}

fn refused(reply: Value) -> String {
    assert_eq!(reply["ok"], false, "{reply}");
    reply["error"].as_str().unwrap().to_string()
}

fn ok(reply: Value) -> Value {
    assert_eq!(reply["ok"], true, "{reply}");
    reply["value"].clone()
}

fn polyline_recipe(name: &str, points: usize) -> Value {
    let points: Vec<Value> = (0..points).map(|i| json!([i as f64, 0.5, 0.25])).collect();
    json!({ "recipe": { "name": name, "steps": [{ "run": "draw.add", "args": { "shape": { "kind": "polyline", "points": points } } }] } })
}

#[test]
fn a_recipe_too_large_to_keep_in_the_settings_is_refused() {
    let mut s = open();
    let why = s.run("recipe.save", &polyline_recipe("Huge", 6_000)).unwrap_err();
    assert!(why.contains("64 KB"), "{why}");
    // Together, the recipes kept hold at most 1 MB.
    let mut refusal = None;
    for i in 0..60 {
        if let Err(why) = s.run("recipe.save", &polyline_recipe(&format!("Part {i}"), 2_000)) {
            refusal = Some(why);
            break;
        }
    }
    let why = refusal.expect("refused before 60 recipes of 40 KB");
    assert!(why.contains("1 MB"), "{why}");
    let kept = serde_json::to_string(&s.settings().agents.recipes).unwrap().len();
    assert!(kept <= 1 << 20, "{kept}");
}

#[test]
fn a_look_agent_changes_no_setting_the_user_keeps() {
    let mut s = allowed("look");
    for (id, args) in [
        ("units.set", json!({ "feet": true })),
        ("import.large_above", json!({ "points": 30_000_000 })),
        ("view.budget", json!({ "points": 3_000_000 })),
        ("layout.save", json!({ "name": "Mine" })),
        ("recipe.record", Value::Null),
    ] {
        let why = refused(call(&mut s, "run", json!({ "id": id, "args": args })));
        assert!(why.contains("Work"), "{id}: {why}");
    }
}

#[test]
fn only_full_control_discards_the_users_recording_or_recipe_run() {
    let mut s = allowed("work");
    // The user records: an agent at Work may not throw it away.
    s.run("recipe.record", &Value::Null).unwrap();
    assert!(refused(call(&mut s, "run", json!({ "id": "recipe.record_cancel" }))).contains("Full control"));
    s.run("recipe.record_cancel", &Value::Null).unwrap();
    // The agent's own recording: it may.
    ok(call(&mut s, "run", json!({ "id": "recipe.record" })));
    ok(call(&mut s, "run", json!({ "id": "recipe.record_cancel" })));
    // The user's recipe run: Full control to cancel; the agent's own: Work.
    s.run("recipe.save", &json!({ "recipe": { "name": "Summary", "steps": [{ "run": "analysis.run", "args": { "job": { "kind": "summary" } } }] } })).unwrap();
    s.run("recipe.run", &json!({ "name": "Summary" })).unwrap();
    assert!(refused(call(&mut s, "run", json!({ "id": "recipe.cancel" }))).contains("Full control"));
    s.run("recipe.cancel", &Value::Null).unwrap();
    ok(call(&mut s, "run", json!({ "id": "recipe.run", "args": { "name": "Summary" } })));
    ok(call(&mut s, "run", json!({ "id": "recipe.cancel" })));
}

#[test]
fn settings_the_user_keeps_stay_out_of_the_processing_log() {
    let mut s = allowed("work");
    for (id, args) in [("units.set", json!({ "feet": true })), ("import.large_above", json!({ "points": 30_000_000 })), ("view.budget", json!({ "points": 3_000_000 })), ("layout.save", json!({ "name": "Mine" }))] {
        ok(call(&mut s, "run", json!({ "id": id, "args": args })));
        s.run(id, &args).unwrap();
    }
    let log: Vec<String> = s.process_log().iter().map(|e| e.command.clone()).collect();
    assert!(log.is_empty(), "{log:?}");
}
