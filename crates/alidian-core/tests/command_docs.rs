//! Every command says what it takes: its arguments, an example and what it
//! does to the project. The table is checked against the commands
//! themselves, so the help an agent reads cannot drift from the code.

mod draw_common;

use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::command;
use alidian_core::command_docs::{self, check, commands_json, doc, effect, known, Effect};
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

/// A session with a cloud, a line, a polygon and a box drawn, a measurement,
/// a clip and a result that holds a grid.
fn fixture() -> Session {
    let mut s = open();
    let objects = json!([
        { "id": "obj-line", "name": "Line 1", "shape": { "kind": "polyline", "points": [at(2.0, 2.0, 0.0), at(9.0, 5.0, 0.0)] } },
        { "id": "obj-poly", "name": "Polygon 1", "shape": { "kind": "polygon", "points": [at(3.0, 3.0, 0.0), at(9.0, 3.0, 0.0), at(9.0, 9.0, 0.0), at(3.0, 9.0, 0.0)] } },
        { "id": "obj-box", "name": "Box 1", "shape": { "kind": "cuboid", "center": at(10.0, 10.0, 2.0), "size": [2.0, 2.0, 4.0], "yaw": 0.0 } },
    ]);
    let measures = json!([{ "kind": "area", "name": "Area 1", "points": [at(1.0, 1.0, 0.0), at(5.0, 1.0, 0.0), at(5.0, 5.0, 0.0)] }]);
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": objects, "measures": measures }).to_string(), false).unwrap();
    s.run("clip.box", &Value::Null).unwrap();
    let scene = s.scenes().next().unwrap().0;
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let mut g = Grid::new([CORNER[0], CORNER[1]], [CORNER[0] + 20.0, CORNER[1] + 20.0], 1.0).unwrap();
    for r in 0..20 {
        for c in 0..20 {
            g.set(c, r, 100.0 + (c + r) as f32 * 0.1);
        }
    }
    let outcome = Outcome { message: "A grid.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    s.update(W / H, H);
    s
}

fn example(id: &str) -> Value {
    let d = doc(id).unwrap_or_else(|| panic!("{id} is documented"));
    if d.example.is_empty() {
        json!({})
    } else {
        serde_json::from_str(d.example).unwrap_or_else(|e| panic!("{id}'s example is JSON: {e}"))
    }
}

/// An error that says an argument is missing or of the wrong kind.
fn about_arguments(error: &str) -> bool {
    ["This needs", "Type the point", "Give the water level", "Give a level", "Paste the control", "Pick the orthophoto"].iter().any(|start| error.starts_with(start))
}

#[test]
fn every_command_is_documented() {
    for spec in command::all() {
        let d = doc(spec.id).unwrap_or_else(|| panic!("{} has no documentation", spec.id));
        assert_eq!(d.id, spec.id);
        let e = example(spec.id);
        assert!(e.is_object(), "{}'s example is an object", spec.id);
        for arg in d.args {
            assert!(!arg.about.is_empty() && arg.about.ends_with('.'), "{}.{} is described in a sentence", spec.id, arg.name);
        }
        // An example shows every required argument, and nothing the command does not take.
        check(spec.id, &e).unwrap_or_else(|why| panic!("{}'s own example fails its check: {why}", spec.id));
    }
    for id in command_docs::documented() {
        assert!(command::find(id).is_some(), "{id} is documented but is no command");
    }
}

#[test]
fn every_example_is_accepted_by_its_command() {
    for spec in command::all() {
        let mut s = fixture();
        if let Err(why) = s.run(spec.id, &example(spec.id)) {
            assert!(!about_arguments(&why), "{} refuses its own example: {why}", spec.id);
        }
    }
}

#[test]
fn required_arguments_are_required() {
    for spec in command::all() {
        let d = doc(spec.id).unwrap();
        for arg in d.args.iter().filter(|a| a.required) {
            let mut without = example(spec.id);
            assert!(without.as_object_mut().unwrap().remove(arg.name).is_some(), "{}'s example shows the required \"{}\"", spec.id, arg.name);
            let why = check(spec.id, &without).expect_err(&format!("{} without \"{}\" is refused by the check", spec.id, arg.name));
            assert!(why.contains(arg.name), "{why}");
            let mut s = fixture();
            assert!(s.run(spec.id, &without).is_err(), "{} without \"{}\" is refused by the command itself, or the argument is not required", spec.id, arg.name);
        }
    }
}

#[test]
fn check_refuses_unknown_and_wrong_kinds() {
    let why = check("view.zoom", &json!({ "factr": 2 })).unwrap_err();
    assert!(why.contains("\"factr\"") && why.contains("\"factor\""), "{why}");
    let why = check("view.zoom", &json!({ "factor": "2" })).unwrap_err();
    assert!(why.contains("\"factor\"") && why.contains("number"), "{why}");
    assert!(check("view.zoom", &json!({ "factor": 2 })).is_ok());
    assert!(check("view.zoom", &json!({ "factor": 2.5 })).is_ok());
    // No arguments at all is an empty object, a null or nothing.
    assert!(check("view.fit", &Value::Null).is_ok());
    assert!(check("view.fit", &json!({})).is_ok());
    let why = check("view.fit", &json!({ "x": 1 })).unwrap_err();
    assert!(why.contains("takes no arguments"), "{why}");
    assert!(check("view.fit", &json!([1, 2])).is_err(), "arguments are an object");
    // Whole numbers, truths, places and lists are told apart.
    assert!(check("view.split", &json!({ "count": 2.5 })).is_err());
    assert!(check("view.grid", &json!({ "on": "yes" })).is_err());
    assert!(check("clip.box", &json!({ "center": [1, 2] })).is_err());
    assert!(check("clip.box", &json!({ "center": [1, 2, 3] })).is_ok());
    assert!(check("clip.polygon", &json!({ "ring": 3 })).is_err());
    // An optional argument given as null is as good as left out.
    assert!(check("view.grid", &json!({ "on": null })).is_ok());
    let why = check("no.such", &json!({})).unwrap_err();
    assert!(why.contains("no command"), "{why}");
}

/// Every run a widget names, anywhere in a topic.
fn runs(v: &Value, out: &mut Vec<Value>) {
    match v {
        Value::Object(map) => {
            // A widget's run: an id of the form area.action beside its arguments.
            if map.get("id").and_then(Value::as_str).is_some_and(|id| id.contains('.')) && map.contains_key("args") {
                out.push(v.clone());
            }
            map.values().for_each(|inner| runs(inner, out));
        }
        Value::Array(list) => list.iter().for_each(|inner| runs(inner, out)),
        _ => {}
    }
}

#[test]
fn what_the_panels_send_passes_the_check() {
    let mut sessions = vec![Session::new(), fixture()];
    for block in ["processing", "terrain", "engineering", "inspection", "extraction", "tracking"] {
        let mut s = fixture();
        // A second cloud brings the choosers that need one (register onto, the earlier scan).
        let built = alidian_core::octree::build(&mut alidian_core::io::MemSource::new(yard()), &alidian_core::octree::BuildOpts::default(), &mut |_| {}).unwrap();
        s.scene_open("later.las", built.tree);
        s.run("survey.block", &json!({ "block": block })).unwrap();
        sessions.push(s);
    }
    let mut seen = 0;
    for s in &sessions {
        let mut found = Vec::new();
        for topic in ["panels", "toolbar", "palette"] {
            runs(&serde_json::from_str::<Value>(&s.snapshot(topic)).unwrap(), &mut found);
        }
        for run in found {
            let id = run["id"].as_str().unwrap();
            assert!(command::find(id).is_some(), "a panel sends {id}, which the command list does not name");
            let args = if run["args"].is_null() { json!({}) } else { run["args"].clone() };
            match run["arg"].as_str() {
                // A widget's own value goes under a name the command knows.
                Some(own) => {
                    assert!(known(id, own), "{id} is sent \"{own}\", which its documentation does not name");
                    for name in args.as_object().unwrap().keys() {
                        assert!(known(id, name), "{id} is sent \"{name}\", which its documentation does not name");
                    }
                }
                None => check(id, &args).unwrap_or_else(|why| panic!("a panel sends {id} {args}: {why}")),
            }
            seen += 1;
        }
    }
    assert!(seen > 300, "the panels were walked ({seen} runs)");
}

#[test]
fn effects_are_sane() {
    for spec in command::all() {
        let (id, e) = (spec.id, effect(spec.id));
        let destroys = [".delete", ".clear", ".remove", ".reset", "_delete", ".reject_all"].iter().any(|end| id.ends_with(end));
        if destroys || ["scene.close", "job.dismiss", "frame.close", "settings.reset", "who.set", "keys.bind", "keys.unbind", "keys.capture", "keys.profile_save", "keys.profile_use"].contains(&id) {
            assert_eq!(e, Effect::Destroy, "{id}");
        } else if (["view.", "nav.", "palette.", "look.", "color."].iter().any(|start| id.starts_with(start)) || id.starts_with("layout.")) && !["view.budget", "layout.save"].contains(&id) {
            assert_eq!(e, Effect::View, "{id}");
        }
    }
    // Picking a tool up changes nothing; what it then makes does.
    for id in ["measure.distance", "draw.polygon", "seg.brush", "tool.select", "draw.select", "survey.block", "analysis.show", "frame.next"] {
        assert_eq!(effect(id), Effect::View, "{id}");
    }
    // Settings the user keeps, and starting a recording, change more than the view.
    for id in ["units.set", "import.large_above", "view.budget", "layout.save", "recipe.record", "recipe.record_cancel", "recipe.cancel"] {
        assert_eq!(effect(id), Effect::Edit, "{id}");
    }
    for id in ["measure.finish", "draw.finish", "analysis.dtm", "analysis.run", "analysis.apply", "label.class_add", "task.act", "draw.rename", "ramp.save", "clip.box", "georef.add", "attr.set"] {
        assert_eq!(effect(id), Effect::Edit, "{id}");
    }
}

#[test]
fn commands_json_finds_by_words() {
    let found = commands_json("dtm", "", 20);
    let list = found["commands"].as_array().unwrap();
    let dtm = list.iter().find(|c| c["id"] == "analysis.dtm").expect("the DTM command is found");
    assert_eq!(dtm["effect"], "edit");
    assert_eq!(dtm["title"], command::find("analysis.dtm").unwrap().title);
    assert!(dtm["args"].as_array().unwrap().iter().any(|a| a["name"] == "cell" && a["kind"] == "number" && a["required"] == false));
    assert!(dtm["example"].is_object());
    // Every word must match; the words may be anywhere in the id, title, group or arguments.
    assert!(commands_json("zoom factor", "", 20)["commands"].as_array().unwrap().iter().any(|c| c["id"] == "view.zoom"));
    assert_eq!(commands_json("zoom nonsenseword", "", 20)["commands"].as_array().unwrap().len(), 0);
    // A group narrows it, a limit caps it and says how many there were.
    let survey = commands_json("", "Survey", 500);
    assert!(survey["commands"].as_array().unwrap().iter().all(|c| c["group"] == "Survey"));
    let few = commands_json("", "", 5);
    assert_eq!(few["commands"].as_array().unwrap().len(), 5);
    assert_eq!(few["total"], command::all().len());
    assert!(few["groups"].as_array().unwrap().iter().any(|g| g == "Survey"));
}
