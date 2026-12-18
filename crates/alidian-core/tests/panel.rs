use alidian_core::command;
use alidian_core::io::MemSource;
use alidian_core::layout::PANELS;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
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

    // Export sits with the files: what comes in, and what goes out.
    let files = panel(&measuring, "files");
    let export = widgets(files).into_iter().find(|w| w["what"] == "export").unwrap().clone();
    assert_eq!(export["args"], json!({ "scene": 0, "name": "yard.las", "format": "las" }));
    s.run("export.format", &json!({ "format": "ply" })).unwrap();
    assert!(s.run("export.format", &json!({ "format": "exe" })).is_err());
    let again = panels(&s);
    let export = widgets(panel(&again, "files")).into_iter().find(|w| w["what"] == "export").unwrap().clone();
    assert_eq!(export["args"]["format"], "ply");
}

#[test]
fn with_nothing_open_the_panels_still_make_sense() {
    let s = Session::new();
    let all = panels(&s);
    assert!(widgets(panel(&all, "files")).iter().all(|w| w["what"] != "export"), "nothing to export yet");
    assert!(widgets(panel(&all, "files")).iter().any(|w| w["label"] == "Choose a file"));
}

/// The first widget of a panel with this label and a command to run.
fn find(all: &Value, id: &str, label: &str) -> Value {
    widgets(panel(all, id)).into_iter().find(|w| (w["label"] == label || w["title"] == label) && (w.get("run").is_some() || w["w"] == "action")).unwrap_or_else(|| panic!("no widget labelled {label} in {id}")).clone()
}

/// What the page does with a widget that has a value: put it into the
/// arguments under the widget's name for it, and run the command.
fn send(s: &mut Session, widget: &Value, value: Value) -> Result<Value, String> {
    let mut args = widget["run"]["args"].clone();
    if !args.is_object() {
        args = json!({});
    }
    args[widget["run"]["arg"].as_str().expect("the widget has a value")] = value;
    s.run(widget["run"]["id"].as_str().unwrap(), &args)
}

fn editor(s: &Session) -> Option<Value> {
    let all = panels(s);
    widgets(panel(&all, "look")).into_iter().find(|w| w["testid"] == "ramp-editor").cloned()
}

#[test]
fn the_ramp_editor_changes_the_picture_as_it_goes_and_saves_a_new_ramp() {
    let mut s = session();
    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    s.run("color.ramp", &json!({ "name": "Heat" })).unwrap();
    assert!(editor(&s).is_none());
    s.run("ramp.edit", &Value::Null).unwrap();
    let open = editor(&s).expect("the editor is open");
    let name = widgets(&open).into_iter().find(|w| w["label"] == "Ramp name").unwrap().clone();
    assert_eq!(name["value"], "Heat copy", "a built-in ramp is edited as a copy");
    let stops = |s: &Session| widgets(&editor(s).unwrap()).into_iter().filter(|w| w["label"].as_str().is_some_and(|l| l.starts_with("Colour of stop"))).count();
    let count = stops(&s);
    assert!(count >= 2);

    let before = s.paint().ramp;
    let colour = widgets(&open).into_iter().find(|w| w["label"] == "Colour of stop 1").unwrap().clone();
    send(&mut s, &colour, json!([255, 0, 255])).unwrap();
    assert_ne!(s.paint().ramp, before, "the cloud shows the ramp being edited");
    s.run("ramp.draft_add", &Value::Null).unwrap();
    assert_eq!(stops(&s), count + 1);
    s.run("ramp.draft_remove", &json!({ "index": 1 })).unwrap();
    assert_eq!(stops(&s), count);
    let position = widgets(&editor(&s).unwrap()).into_iter().find(|w| w["label"] == "Position of stop 1").unwrap().clone();
    send(&mut s, &position, json!(1.7)).unwrap();
    assert!(widgets(&editor(&s).unwrap()).iter().all(|w| w["label"] != "Position of stop 1" || w["value"].as_f64().unwrap() <= 1.0), "positions stay between 0 and 1");

    send(&mut s, &name, json!("Site")).unwrap();
    s.run("ramp.draft_save", &Value::Null).unwrap();
    assert!(editor(&s).is_none(), "saving closes the editor");
    assert_eq!(s.settings().ramp, "Site");
    assert!(s.settings().ramps.iter().any(|r| r.name() == "Site" && r.stops().iter().any(|stop| stop.1 == [255, 0, 255])));
    let all = panels(&s);
    find(&all, "look", "Delete the Site ramp");

    // A built-in name is refused and the editor stays open; Cancel drops the draft.
    s.run("ramp.edit", &Value::Null).unwrap();
    s.run("ramp.draft_name", &json!({ "name": "Heat" })).unwrap();
    assert!(s.run("ramp.draft_save", &Value::Null).is_err());
    assert!(editor(&s).is_some());
    for _ in 0..40 {
        let _ = s.run("ramp.draft_remove", &json!({ "index": 0 }));
    }
    assert_eq!(stops(&s), 2, "a ramp keeps two stops at least");
    s.run("ramp.draft_cancel", &Value::Null).unwrap();
    assert!(editor(&s).is_none());
    assert_eq!(s.settings().ramp, "Site");
    assert!(s.run("ramp.draft_add", &Value::Null).is_err(), "nothing is being edited");
}

#[test]
fn a_box_is_sized_from_its_own_fields() {
    let mut s = session();
    s.run("clip.box", &Value::Null).unwrap();
    let all = panels(&s);
    send(&mut s, &find(&all, "clip", "Width of Box 1"), json!(12.5)).unwrap();
    send(&mut s, &find(&all, "clip", "Height of Box 1"), json!(3)).unwrap();
    let clip: Value = serde_json::from_str(&s.snapshot("clip")).unwrap();
    assert_eq!(clip["items"][0]["half"][0], 6.25);
    assert_eq!(clip["items"][0]["half"][2], 1.5);
    assert!(send(&mut s, &find(&all, "clip", "Depth of Box 1"), json!(0)).is_err(), "a box needs some size");
}

#[test]
fn a_command_takes_the_next_key_pressed_as_its_own() {
    let mut s = Session::new();
    let keys_of = |s: &Session, id: &str| -> Vec<String> {
        let commands: Value = serde_json::from_str(&s.snapshot("commands")).unwrap();
        let found = commands.as_array().unwrap().iter().find(|c| c["id"] == id).unwrap().clone();
        serde_json::from_value(found["keys"].clone()).unwrap()
    };
    let all = panels(&s);
    let give = find(&all, "keys", "+");
    assert!(give["title"].as_str().unwrap().starts_with("Give "));
    s.run("keys.capture", &json!({ "id": "measure.angle" })).unwrap();
    let waiting = panels(&s);
    assert!(widgets(panel(&waiting, "keys")).iter().any(|w| w["testid"] == "keys-hint"));
    assert!(!s.key("Shift", "ShiftLeft", 4, false), "a modifier alone is not a key yet");
    assert!(s.key("q", "KeyQ", 0, false));
    assert_eq!(keys_of(&s, "measure.angle"), ["Q"]);
    let measure: Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    assert_eq!(measure["tool"], "select", "the key that was being set does not run anything");
    s.key("q", "KeyQ", 0, false);
    let measure: Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    assert_eq!(measure["tool"], "measure.angle", "and now it does");
    s.run("tool.select", &Value::Null).unwrap();

    // A key in use is refused with the reason; Escape stops waiting.
    s.run("keys.capture", &json!({ "id": "measure.slope" })).unwrap();
    s.key("d", "KeyD", 0, false);
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("already used"), "{status}");
    assert!(keys_of(&s, "measure.slope").is_empty());
    s.run("keys.capture", &json!({ "id": "measure.slope" })).unwrap();
    assert!(s.key("Escape", "Escape", 0, false));
    assert!(keys_of(&s, "measure.slope").is_empty());
    let all = panels(&s);
    assert!(!widgets(panel(&all, "keys")).iter().any(|w| w["testid"] == "keys-hint"));

    // The list can be narrowed by name, group or key.
    s.run("keys.filter", &json!({ "text": "slope" })).unwrap();
    let all = panels(&s);
    let rows: Vec<String> = widgets(panel(&all, "keys")).into_iter().filter(|w| w["w"] == "row").map(|w| w["label"].as_str().unwrap().to_string()).collect();
    assert!(!rows.is_empty() && rows.iter().all(|r| r.to_lowercase().contains("slope")), "{rows:?}");
    s.run("keys.filter", &json!({ "text": "Ctrl+K" })).unwrap();
    let all = panels(&s);
    assert!(widgets(panel(&all, "keys")).iter().any(|w| w["w"] == "row" && w["label"] == "Open the command list"));
}

#[test]
fn the_settings_panel_keeps_layouts_and_the_point_budget() {
    let mut s = session();
    let all = panels(&s);
    send(&mut s, &find(&all, "settings", "Save the layout as"), json!("Survey")).unwrap();
    let all = panels(&s);
    find(&all, "settings", "Use the Survey layout");
    find(&all, "settings", "Delete the Survey layout");
    send(&mut s, &find(&all, "settings", "Point budget"), json!(3_000_000)).unwrap();
    assert_eq!(s.budget, 3_000_000);
    let glide = find(&all, "settings", "Glide between views");
    assert_eq!(glide["on"], false, "the test session jumps");
    s.run(glide["run"]["id"].as_str().unwrap(), &glide["run"]["args"]).unwrap();
    let view: Value = serde_json::from_str(&s.snapshot("view")).unwrap();
    assert_eq!(view["motion"], true);
}

#[test]
fn the_size_at_which_files_are_indexed_in_parts_is_a_setting() {
    let mut s = Session::new();
    assert_eq!(s.settings().large_above, alidian_core::octree::OUT_OF_CORE_ABOVE);
    let all = panels(&s);
    send(&mut s, &find(&all, "settings", "Index in parts above"), json!(5_000_000)).unwrap();
    assert_eq!(s.settings().large_above, 5_000_000);
    s.run("import.large_above", &json!({ "points": 3 })).unwrap();
    assert_eq!(s.settings().large_above, 10_000, "kept to a sensible least");
    let mut fresh = Session::new();
    fresh.apply_settings(alidian_core::settings::Settings::from_json(&s.settings().to_json()));
    assert_eq!(fresh.settings().large_above, 10_000, "and kept with the other settings");
}

#[test]
fn a_note_on_a_finished_file_shows_with_it() {
    let mut s = Session::new();
    let job = s.job_begin("site.laz");
    s.job_ready(job, 0, 60_000, "LAZ", Vec::new());
    s.job_note(job, "opened at once: indexed on an earlier visit");
    let all = panels(&s);
    let card = widgets(panel(&all, "files")).into_iter().find(|w| w["testid"] == "job").unwrap().clone();
    assert!(widgets(&card).iter().any(|w| w["text"] == "60,000 points, LAZ, opened at once: indexed on an earlier visit"), "{card}");
    let jobs: Value = serde_json::from_str(&s.snapshot("jobs")).unwrap();
    assert_eq!(jobs[0]["note"], "opened at once: indexed on an earlier visit", "the note travels with the job");
}

#[test]
fn closing_a_file_closes_its_scene_and_lets_its_reader_go() {
    let mut s = Session::new();
    let points = (0..500).map(|i| [f64::from(i % 25), f64::from(i / 25), 0.0]).collect();
    let tree = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap().tree;
    let job = s.job_begin("yard.las");
    let scene = s.scene_open("yard.las", tree);
    s.job_ready(job, scene, 500, "LAS", Vec::new());
    let all = panels(&s);
    let close = find(&all, "files", "Close yard.las");
    s.run(close["run"]["id"].as_str().unwrap(), &close["run"]["args"]).unwrap();
    assert_eq!(s.scenes().count(), 0, "the points are gone from the view");
    let jobs: Value = serde_json::from_str(&s.snapshot("jobs")).unwrap();
    assert_eq!(jobs, json!([]), "and its card with them");
    assert_eq!(s.take_closed(), [scene], "the page is told to let the file's reader go");
    assert!(s.take_closed().is_empty(), "once");
}

#[test]
fn kept_indexes_can_be_cleared_from_settings() {
    let s = Session::new();
    let all = panels(&s);
    let clear = find(&all, "settings", "Clear kept indexes");
    assert_eq!(clear["w"], "action");
    assert_eq!(clear["what"], "clear-cache");
}

#[test]
fn a_text_files_columns_can_be_changed_and_the_file_read_again() {
    use alidian_core::io::TextLayout;
    let mut s = Session::new();
    let points = (0..300).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let tree = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap().tree;
    let job = s.job_begin("scan.txt");
    let scene = s.scene_open("scan.txt", tree);
    s.job_ready(job, scene, 300, "XYZ", Vec::new());
    let roles = |r: &[&str]| r.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    s.job_layout(job, TextLayout { names: roles(&["Column 1", "Column 2", "Column 3", "Column 4"]), sample: roles(&["1", "2", "3", "0.5"]), roles: roles(&["x", "y", "z", "intensity"]) });

    let all = panels(&s);
    let fourth = find(&all, "files", "Column 4 (0.5)");
    assert_eq!(fourth["w"], "select");
    assert_eq!(fourth["value"], "intensity");
    send(&mut s, &fourth, json!("skip")).unwrap();
    let all = panels(&s);
    assert_eq!(find(&all, "files", "Column 4 (0.5)")["value"], "skip");
    let again = find(&all, "files", "Read scan.txt again with these columns");
    s.run(again["run"]["id"].as_str().unwrap(), &again["run"]["args"]).unwrap();
    assert_eq!(s.take_rereads(), [(job, roles(&["x", "y", "z", "skip"]))]);
    assert_eq!(s.scenes().count(), 0, "the old reading is closed");
    let jobs: Value = serde_json::from_str(&s.snapshot("jobs")).unwrap();
    assert_eq!(jobs[0]["state"], "reading");

    // Columns without x, y and z are refused before anything is closed.
    let job2 = s.job_begin("bad.txt");
    s.job_ready(job2, u32::MAX, 0, "XYZ", Vec::new());
    s.job_layout(job2, TextLayout { names: roles(&["a", "b", "c"]), sample: roles(&["1", "2", "3"]), roles: roles(&["x", "y", "z"]) });
    s.run("job.column", &json!({ "id": job2, "column": 2, "role": "skip" })).unwrap();
    assert!(s.run("job.reread", &json!({ "id": job2 })).unwrap_err().contains("z"));
}

#[test]
fn third_party_notices_are_one_click_away_in_settings() {
    let all = panels(&Session::new());
    let notices = find(&all, "settings", "Third-party notices");
    assert_eq!((notices["w"].as_str(), notices["what"].as_str()), (Some("action"), Some("notices")));
}

/// Widgets that hold a value and are not inside a row, which would show
/// their label beside them. A field with a hint inside it (a search box)
/// needs no label of its own.
fn unlabelled(widget: &Value, in_row: bool, out: &mut Vec<String>) {
    let kind = widget["w"].as_str().unwrap_or("");
    let needs = matches!(kind, "number" | "select" | "color") || (kind == "field" && widget["placeholder"].as_str().unwrap_or("").is_empty());
    if needs && !in_row {
        out.push(format!("{kind} {}", widget["label"]));
    }
    for key in ["items", "widgets"] {
        if let Some(children) = widget.get(key).and_then(Value::as_array) {
            children.iter().for_each(|c| unlabelled(c, kind == "row", out));
        }
    }
}

#[test]
fn every_value_widget_shows_its_label() {
    let mut s = session();
    // A labelled box chosen and its label's form open, so the Draw,
    // Attributes, Labels and Validation panels show their fields.
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    s.place_box([10.0, 10.0, 1.0], [4.0, 1.8, 1.5], 0.0).unwrap();
    s.run("label.edit", &json!({ "id": "car" })).unwrap();
    let mut out = Vec::new();
    for p in panels(&s).as_array().unwrap() {
        unlabelled(p, false, &mut out);
    }
    assert!(out.is_empty(), "shown without their labels: {out:#?}");
}
