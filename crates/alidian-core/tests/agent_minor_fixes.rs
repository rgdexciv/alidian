//! The agents block's deferred minors, each pinned: a recipe too large to
//! keep in the settings is refused; an agent at Look changes no setting the
//! user keeps and never discards the user's recording or recipe run.

mod draw_common;

use draw_common::*;
use serde_json::{json, Value};

fn allowed(level: &str) -> alidian_core::session::Session {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.run("agents.level", &json!({ "level": level })).unwrap();
    s
}

fn call(s: &mut alidian_core::session::Session, tool: &str, args: Value) -> Value {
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

fn newest_step(s: &alidian_core::session::Session) -> Value {
    let agents: Value = serde_json::from_str(&s.snapshot("agents")).unwrap();
    agents["steps"][0].clone()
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
fn a_restore_keeps_the_log_of_point_changes_that_stay() {
    use alidian_core::analysis::Outcome;
    let mut s = allowed("full");
    let distance = |dx: f64| json!({ "kind": "distance", "points": [at(8.0, 8.0, 0.0), at(8.0 + dx, 8.0, 0.0)] });
    s.run("measure.add", &distance(4.0)).unwrap();
    let cp = ok(call(&mut s, "checkpoint", json!({})));
    // After the checkpoint: a measurement (the restore takes it back) and a
    // classification (its point changes stay in the cloud).
    s.run("measure.add", &distance(6.0)).unwrap();
    let scene = s.scenes().next().unwrap().0;
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "classify" } })).unwrap();
    let job = s.take_analyses()[0].0;
    s.analysis_done(job, &serde_json::to_string(&Outcome { message: "Classified.".into(), undo: Some(3), updated: 10, ..Outcome::default() }).unwrap()).unwrap();
    ok(call(&mut s, "restore", json!({ "project": cp["project"], "clips": cp["clips"] })));
    let log: Vec<String> = s.process_log().iter().map(|e| e.command.clone()).collect();
    assert_eq!(log, ["measure.add", "analysis.run", "checkpoint.restore"], "the classification that stays is still said");
}

#[test]
fn control_points_an_agent_opened_are_logged_as_the_agents() {
    let mut s = allowed("work");
    let step = ok(call(&mut s, "open", json!({ "as": "controls", "files": [{ "name": "gcp.csv", "size": 20 }] })))["step"].as_u64().unwrap();
    s.agent_run_as(step, "georef.paste", &json!({ "text": "name,E,N,H\nP1,10,20,3\n" })).unwrap();
    let last = s.process_log().last().cloned().unwrap();
    assert_eq!((last.command.as_str(), last.who.as_str(), last.agent), ("georef.paste", "Test agent", true));
    // A step that is not an agent's opening runs nothing.
    assert!(s.agent_run_as(9_999, "georef.paste", &json!({ "text": "P2,1,2,3\n" })).is_err());
}

#[test]
fn the_page_finishes_steps_in_the_engines_words_and_never_leaves_one_waiting() {
    let mut s = allowed("work");
    let plan = ok(call(&mut s, "look", json!({})));
    assert_eq!(plan["fail"], "The view could not be read.");
    s.agent_done(plan["step"].as_u64().unwrap(), true, "");
    assert_eq!(newest_step(&s)["answer"], "Looked at view 0.");
    let plan = ok(call(&mut s, "save", json!({ "what": "picture" })));
    s.agent_done(plan["step"].as_u64().unwrap(), true, "");
    assert_eq!(newest_step(&s)["answer"], "Saved alidian-view.png.");
    let plan = ok(call(&mut s, "open", json!({ "files": [{ "name": "a.las", "size": 10 }] })));
    assert_eq!(plan["fail"], "The cloud could not be opened.");
    // Cancelled, or the link closed, while the files came: said, not left at "…".
    s.agent_done(plan["step"].as_u64().unwrap(), false, "");
    let row = newest_step(&s);
    assert_eq!(row["ok"], false);
    assert!(row["answer"].as_str().unwrap().contains("before the page finished"), "{row}");
    // A .alidian file opens only as a project: the engine refuses it, so the page need not.
    assert!(refused(call(&mut s, "open", json!({ "as": "cloud", "files": [{ "name": "site.alidian", "size": 10 }] }))).contains("project"));
}

#[test]
fn a_second_tab_says_it_is_busy_once_and_the_panel_keeps_saying_it() {
    let mut s = open();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    let busy = "Another Alidian tab is connected to the agents.";
    s.agent_busy(busy);
    assert_eq!(message(&s), busy);
    s.say("Something else.");
    s.agent_busy(busy);
    assert_eq!(message(&s), "Something else.", "said once, not every time the tab tries again");
    let agents: Value = serde_json::from_str(&s.snapshot("agents")).unwrap();
    assert_eq!(agents["busy"], true);
    assert!(texts(&panel(&s, "agents")).contains(busy), "the panel keeps saying it");
    // Taken at last: no longer busy; busy again later is said again.
    s.agent_connected(vec!["Claude Code".into()]);
    let agents: Value = serde_json::from_str(&s.snapshot("agents")).unwrap();
    assert_eq!(agents["busy"], false);
    s.agent_busy(busy);
    assert_eq!(message(&s), busy);
}

#[test]
fn the_agents_panel_sets_the_port_and_says_how_to_connect_from_anywhere() {
    let mut s = open();
    let port = widget(&panel(&s, "agents"), "Port").expect("a port field");
    press(&mut s, &port, Some(json!("47140"))).unwrap();
    assert_eq!(s.settings().agents.port, 47140);
    let said = texts(&panel(&s, "agents"));
    assert!(said.contains("connects to alidian-mcp on port 47140"), "{said}");
    assert!(!said.contains("listens"), "{said}");
    assert!(said.contains("--http"), "web agents: {said}");
    assert!(said.to_lowercase().contains("local network"), "{said}");
    assert!(press(&mut s, &port, Some(json!("80"))).unwrap_err().contains("1024"));
    // A recipe kept can be saved as a file, for alidian-mcp's recipes folder or another computer.
    s.run("recipe.save", &json!({ "recipe": { "name": "Mine", "steps": [{ "run": "analysis.run", "args": { "job": { "kind": "summary" } } }] } })).unwrap();
    let save = widget(&panel(&s, "agents"), "Save as file").expect("a save action on a kept recipe");
    assert_eq!(save["what"], "save-recipe");
    assert_eq!(save["args"]["file"], "Mine.json");
    let file: Value = serde_json::from_str(&s.recipe_file("Mine").unwrap()).unwrap();
    assert_eq!(file["name"], "Mine");
    assert_eq!(file["steps"][0]["run"], "analysis.run");
    assert!(s.recipe_file("Nothing").is_none());
}
