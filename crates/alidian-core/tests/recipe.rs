//! Recipes: a pipeline in one call. A recipe is a named list of commands,
//! written for "the cloud being worked on", so it runs on any file. Alidian
//! waits for each step's work before the next, stops at the first failure and
//! says which step failed. What the user does by hand can be recorded as one.

mod draw_common;

use alidian_core::analysis::{run, Job, MemoryCloud};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use alidian_core::settings::Settings;
use draw_common::*;
use serde_json::{json, Value};

/// The yard, its points classed as ground already: this test's worker does
/// not write the classes a classification finds back into the index.
fn built() -> Built {
    let points = yard();
    let class = vec![2; points.len()];
    octree::build(&mut MemSource::new(points).with_class(class), &BuildOpts::default(), &mut |_| {}).unwrap()
}

/// A session with the yard open, and its index for the worker.
fn site() -> (Session, Built, u32) {
    let b = built();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    let scene = s.scene_open("yard.las", b.tree.clone());
    s.resize(W, H);
    s.update(W / H, H);
    (s, b, scene)
}

/// The cloud's worker: answer every analysis waiting, for real.
fn work(s: &mut Session, b: &Built) -> usize {
    let jobs = s.take_analyses();
    let n = jobs.len();
    for (job, _, spec) in jobs {
        let job_spec: Job = serde_json::from_str(&spec).unwrap();
        match run(&job_spec, &MemoryCloud::new(&b.tree, &b.chunks), &mut |_| {}) {
            Ok(out) => s.analysis_done(job, &serde_json::to_string(&out).unwrap()).unwrap(),
            Err(why) => s.analysis_failed(job, &why),
        }
    }
    n
}

/// Let the session step, the worker answer, until the recipe is done.
fn settle(s: &mut Session, b: &Built) {
    for _ in 0..50 {
        s.update(W / H, H);
        work(s, b);
        if state(s)["recipe"]["done"] == true {
            return;
        }
    }
    panic!("the recipe did not finish: {}", state(s)["recipe"]);
}

fn state(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("agents")).unwrap()
}

fn recipe(name: &str, steps: Value) -> Value {
    json!({ "recipe": { "name": name, "steps": steps } })
}

#[test]
fn a_recipe_runs_its_steps_in_order_waiting_for_work() {
    let (mut s, b, _) = site();
    s.run("recipe.save", &recipe("Two steps", json!([
        { "run": "analysis.run", "args": { "job": { "kind": "summary" } } },
        { "run": "measure.add", "args": { "kind": "point", "points": [at(1.0, 1.0, 0.0)] } },
    ]))).unwrap();
    s.run("recipe.run", &json!({ "name": "Two steps" })).unwrap();
    assert_eq!(state(&s)["recipe"]["step"], 1);
    assert_eq!(state(&s)["recipe"]["of"], 2);
    // The first step's analysis has not come back: the second waits.
    for _ in 0..3 {
        s.update(W / H, H);
    }
    assert!(s.measures().is_empty(), "the second step waits for the first's work");
    assert_eq!(state(&s)["recipe"]["waiting"], true);
    assert_eq!(work(&mut s, &b), 1);
    settle(&mut s, &b);
    assert_eq!(s.measures().len(), 1);
    let done = &state(&s)["recipe"];
    assert_eq!(done["name"], "Two steps");
    assert!(done["failed_at"].is_null(), "{done}");
}

#[test]
fn the_topo_survey_runs_through_on_its_own_results() {
    let (mut s, b, _) = site();
    s.run("recipe.run", &json!({ "name": "Topo survey" })).unwrap();
    settle(&mut s, &b);
    let done = &state(&s)["recipe"];
    assert!(done["failed_at"].is_null(), "{done}");
    let analysis: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let titles: Vec<&str> = analysis["results"].as_array().unwrap().iter().map(|r| r["title"].as_str().unwrap()).collect();
    assert!(titles.contains(&"DTM"), "{titles:?}");
    // The last step ran on the DTM the recipe made: "$last:DTM" was its number.
    let dtm = analysis["results"].as_array().unwrap().iter().find(|r| r["title"] == "DTM").unwrap()["id"].clone();
    let contours = s.process_log().iter().find(|e| e.command == "analysis.contours").expect("the contours step ran").clone();
    let args: Value = serde_json::from_str(&contours.args).unwrap();
    assert_eq!(args["result"], dtm, "{args}");
}

#[test]
fn a_failed_step_stops_it_and_says_which() {
    let (mut s, b, _) = site();
    s.run("recipe.save", &recipe("Broken", json!([
        { "run": "analysis.run", "args": { "job": { "kind": "summary" } } },
        { "run": "analysis.contours", "args": { "result": 999 } },
        { "run": "measure.add", "args": { "kind": "point", "points": [at(1.0, 1.0, 0.0)] } },
    ]))).unwrap();
    s.run("recipe.run", &json!({ "name": "Broken" })).unwrap();
    settle(&mut s, &b);
    let done = &state(&s)["recipe"];
    assert_eq!(done["failed_at"], 2, "{done}");
    assert!(done["why"].as_str().unwrap().len() > 5);
    assert!(s.measures().is_empty(), "nothing after the failure ran");
}

#[test]
fn cancel_stops_before_the_next_step() {
    let (mut s, b, _) = site();
    s.run("recipe.save", &recipe("Long", json!([
        { "run": "analysis.run", "args": { "job": { "kind": "summary" } } },
        { "run": "measure.add", "args": { "kind": "point", "points": [at(1.0, 1.0, 0.0)] } },
    ]))).unwrap();
    s.run("recipe.run", &json!({ "name": "Long" })).unwrap();
    s.run("recipe.cancel", &Value::Null).unwrap();
    settle(&mut s, &b);
    assert_eq!(state(&s)["recipe"]["cancelled"], true);
    assert!(s.measures().is_empty());
    // A second recipe cannot start while one runs.
    s.run("recipe.run", &json!({ "name": "Long" })).unwrap();
    assert!(s.run("recipe.run", &json!({ "name": "Long" })).unwrap_err().contains("running"));
}

#[test]
fn recording_keeps_edits_and_leaves_views_out() {
    let (mut s, b, scene) = site();
    s.run("recipe.record", &Value::Null).unwrap();
    assert_eq!(state(&s)["recording"]["steps"], 0);
    s.run("view.top", &Value::Null).unwrap();
    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    s.run("analysis.dtm", &json!({ "scene": scene, "cell": 2 })).unwrap();
    work(&mut s, &b);
    let dtm = s.process_log().iter().filter(|e| e.command.starts_with("result")).count();
    assert_eq!(dtm, 1);
    let newest = serde_json::from_str::<Value>(&s.snapshot("analysis")).unwrap()["results"].as_array().unwrap().last().unwrap()["id"].as_u64().unwrap();
    s.run("analysis.contours", &json!({ "result": newest, "minor": 1 })).unwrap();
    s.run("recipe.record_stop", &json!({ "name": "My terrain", "about": "DTM and contours" })).unwrap();
    let kept = s.settings().agents.recipes;
    let mine = kept.iter().find(|r| r.name == "My terrain").expect("kept with the settings");
    let steps: Vec<(String, Value)> = mine.steps.iter().map(|st| (st.run.clone(), st.args.clone())).collect();
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert_eq!(steps[0].0, "analysis.dtm");
    assert!(steps[0].1.get("scene").is_none(), "the working cloud is not fixed in a recording");
    assert_eq!(steps[1].0, "analysis.contours");
    assert_eq!(steps[1].1["result"], "$last:DTM", "the newest DTM is named as the recipe's own: {:?}", steps[1].1);
    assert_eq!(mine.about, "DTM and contours");
}

#[test]
fn things_made_by_clicks_are_recorded_as_coordinates_and_replay_on_another_cloud() {
    let (mut s, b, scene) = site();
    s.update(W / H, H);
    s.run("recipe.record", &Value::Null).unwrap();
    s.run("measure.distance", &Value::Null).unwrap();
    // Clicks need the cloud's parts in view.
    for _ in 0..50 {
        s.update(W / H, H);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (sc, node) in wanted {
            s.node_load(sc, node, b.chunks[node as usize].clone());
        }
    }
    click(&mut s, at(2.0, 2.0, 0.0));
    click(&mut s, at(5.0, 6.0, 0.0));
    s.run("recipe.record_stop", &json!({ "name": "A distance" })).unwrap();
    let kept = s.settings().agents.recipes;
    let r = kept.iter().find(|r| r.name == "A distance").unwrap();
    assert_eq!(r.steps.len(), 1);
    assert_eq!(r.steps[0].run, "measure.add");
    assert_eq!(r.steps[0].args["kind"], "distance");
    // Replayed on another cloud: the same measurement again.
    s.scene_close(scene);
    let b2 = built();
    s.scene_open("yard-again.las", b2.tree.clone());
    s.run("recipe.run", &json!({ "name": "A distance" })).unwrap();
    settle(&mut s, &b2);
    assert_eq!(s.measures().len(), 2);
}

#[test]
fn a_brush_stroke_is_noted_not_recorded() {
    let mut s = open();
    s.run("recipe.record", &Value::Null).unwrap();
    s.run("seg.brush", &Value::Null).unwrap();
    let from = on_screen(&s, at(2.0, 2.0, 0.0));
    let to = on_screen(&s, at(6.0, 2.0, 0.0));
    drag(&mut s, from, to);
    s.run("measure.add", &json!({ "kind": "point", "points": [at(1.0, 1.0, 0.0)] })).unwrap();
    s.run("recipe.record_stop", &json!({ "name": "Painted" })).unwrap();
    let r = s.settings().agents.recipes.into_iter().find(|r| r.name == "Painted").unwrap();
    assert_eq!(r.steps.len(), 1, "only the measurement");
    assert!(r.note.contains("brush"), "the recipe says the stroke was left out: {}", r.note);
}

#[test]
fn recipes_are_kept_with_the_settings() {
    let (mut s, _, _) = site();
    s.run("recipe.save", &recipe("Mine", json!([{ "run": "view.top" }, { "run": "analysis.dtm", "args": { "cell": 1 } }]))).unwrap();
    let text = serde_json::to_string(&s.settings()).unwrap();
    let mut t = Session::new();
    t.apply_settings(Settings::from_json(&text));
    assert!(t.settings().agents.recipes.iter().any(|r| r.name == "Mine" && r.steps.len() == 2));
    t.run("recipe.delete", &json!({ "name": "Mine" })).unwrap();
    assert!(t.settings().agents.recipes.is_empty());
    assert!(t.run("recipe.delete", &json!({ "name": "Mine" })).is_err());
}

#[test]
fn builtin_names_cannot_be_overwritten_or_deleted() {
    let (mut s, _, _) = site();
    assert!(s.run("recipe.save", &recipe("Topo survey", json!([{ "run": "view.top" }]))).unwrap_err().contains("built in"));
    assert!(s.run("recipe.delete", &json!({ "name": "Topo survey" })).unwrap_err().contains("built in"));
    s.run("recipe.record", &Value::Null).unwrap();
    s.run("measure.add", &json!({ "kind": "point", "points": [at(1.0, 1.0, 0.0)] })).unwrap();
    assert!(s.run("recipe.record_stop", &json!({ "name": "Clean and classify" })).unwrap_err().contains("built in"));
}

#[test]
fn bad_recipes_are_refused() {
    let (mut s, _, _) = site();
    let why = s.run("recipe.save", &recipe("A", json!([{ "run": "no.such" }]))).unwrap_err();
    assert!(why.contains("Step 1") && why.contains("no command"), "{why}");
    let why = s.run("recipe.save", &recipe("A", json!([{ "run": "view.top" }, { "run": "view.zoom", "args": { "factr": 2 } }]))).unwrap_err();
    assert!(why.contains("Step 2") && why.contains("factr"), "{why}");
    for forbidden in ["agents.level", "palette.run", "recipe.run"] {
        assert!(s.run("recipe.save", &recipe("A", json!([{ "run": forbidden, "args": { "level": "full", "name": "A" } }]))).is_err(), "{forbidden}");
    }
    let many: Vec<Value> = (0..201).map(|_| json!({ "run": "view.top" })).collect();
    assert!(s.run("recipe.save", &recipe("A", json!(many))).unwrap_err().contains("200"));
    assert!(s.run("recipe.save", &recipe("", json!([{ "run": "view.top" }]))).is_err());
    assert!(s.run("recipe.save", &recipe("Empty", json!([]))).is_err());
    for i in 0..64 {
        s.run("recipe.save", &recipe(&format!("R{i}"), json!([{ "run": "view.top" }]))).unwrap();
    }
    assert!(s.run("recipe.save", &recipe("R64", json!([{ "run": "view.top" }]))).unwrap_err().contains("64"));
    // Saving again under a name already kept replaces it.
    s.run("recipe.save", &recipe("R1", json!([{ "run": "view.iso" }]))).unwrap();
    assert_eq!(s.settings().agents.recipes.len(), 64);
}

#[test]
fn an_agents_recipe_keeps_to_the_agents_level() {
    let (mut s, b, _) = site();
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.run("recipe.save", &recipe("Clears", json!([{ "run": "measure.add", "args": { "kind": "point", "points": [at(1.0, 1.0, 0.0)] } }, { "run": "measure.clear" }]))).unwrap();
    let reply = s.agent(&json!({ "tool": "run", "agent": "agy", "args": { "id": "recipe.run", "args": { "name": "Clears" } } }));
    assert_eq!(reply["ok"], true, "{reply}");
    settle(&mut s, &b);
    let done = &state(&s)["recipe"];
    assert_eq!(done["failed_at"], 2, "measure.clear needs Full control: {done}");
    assert_eq!(s.measures().len(), 1);
    assert_eq!(s.process_log().last().unwrap().who, "agy", "the steps are the agent's");
    // Stop ends an agent's recipe.
    s.run("recipe.save", &recipe("Slow", json!([{ "run": "analysis.run", "args": { "job": { "kind": "summary" } } }, { "run": "measure.add", "args": { "kind": "point", "points": [at(2.0, 2.0, 0.0)] } }]))).unwrap();
    s.agent(&json!({ "tool": "run", "agent": "agy", "args": { "id": "recipe.run", "args": { "name": "Slow" } } }));
    s.run("agents.stop", &Value::Null).unwrap();
    settle(&mut s, &b);
    assert_eq!(state(&s)["recipe"]["cancelled"], true);
    assert_eq!(s.measures().len(), 1);
}

#[test]
fn every_builtin_step_passes_the_check() {
    let s = Session::new();
    let topic = serde_json::from_str::<Value>(&s.snapshot("agents")).unwrap();
    let builtin: Vec<&Value> = topic["recipes"].as_array().unwrap().iter().filter(|r| r["builtin"] == true).collect();
    assert_eq!(builtin.len(), 4, "{builtin:?}");
    for r in builtin {
        alidian_core::agent::recipe::validate(&serde_json::from_value(r.clone()).unwrap()).unwrap_or_else(|why| panic!("{}: {why}", r["name"]));
    }
}
