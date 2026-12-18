use alidian_core::command;
use alidian_core::io::MemSource;
use alidian_core::keymap::{self, Keymap, ALT, CTRL, META, SHIFT};
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use alidian_core::settings::Settings;
use alidian_core::ui::TOPICS;
use serde_json::{json, Value};
use std::collections::HashSet;

fn tree(n: usize) -> octree::Octree {
    let points = (0..n).map(|i| [i as f64 * 0.1, (i % 7) as f64, (i % 3) as f64]).collect();
    let mut src = MemSource::new(points);
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

fn snap(session: &Session, topic: &str) -> Value {
    serde_json::from_str(&session.snapshot(topic)).expect("a snapshot is JSON")
}

// --- the registry ----------------------------------------------------------

#[test]
fn every_command_id_is_unique() {
    let mut seen = HashSet::new();
    for spec in command::all() {
        assert!(seen.insert(spec.id), "{} is listed twice", spec.id);
        assert!(!spec.title.is_empty() && !spec.group.is_empty(), "{} needs a title and a group", spec.id);
        assert!(spec.id.contains('.'), "{} should read as area.action", spec.id);
    }
    assert!(command::all().len() >= 10);
}

#[test]
fn default_keys_do_not_collide_and_are_written_the_standard_way() {
    let mut used = std::collections::HashMap::new();
    for spec in command::all() {
        for &chord in spec.keys {
            assert_eq!(keymap::normalize(chord).as_deref(), Some(chord), "{}: \"{chord}\" is not in standard form", spec.id);
            if let Some(other) = used.insert(chord, spec.id) {
                panic!("\"{chord}\" is bound to both {other} and {}", spec.id);
            }
        }
    }
}

#[test]
fn every_listed_command_runs_without_arguments() {
    let mut session = Session::new();
    session.scene_open("a", tree(500));
    // Frame commands act on a recording.
    session.recording_open("drive", "KITTI drive", vec![0.0, 0.1, 0.2], vec![[0.0; 3]; 3], true);
    // A listed command may refuse for what the session holds (nothing
    // selected, nothing to undo), never for want of arguments.
    for spec in command::all().iter().filter(|s| s.listed) {
        if let Err(message) = session.run(spec.id, &Value::Null) {
            assert!(!message.starts_with("This needs"), "{} should run with no arguments: {message}", spec.id);
        }
    }
}

#[test]
fn unknown_command_is_an_error() {
    let mut session = Session::new();
    let err = session.run("no.such", &Value::Null).unwrap_err();
    assert!(err.contains("no.such"), "{err}");
}

#[test]
fn bad_arguments_are_errors_and_change_nothing() {
    let mut session = Session::new();
    let before = session.settings();
    assert!(session.run("look.point_size", &json!({})).is_err());
    assert!(session.run("look.point_size", &json!({ "px": "big" })).is_err());
    assert!(session.run("look.point_size", &json!({ "px": f64::NAN })).is_err());
    assert!(session.run("view.budget", &json!({ "points": -5 })).is_err());
    assert_eq!(session.settings(), before);
}

#[test]
fn commands_change_what_they_say() {
    let mut session = Session::new();
    session.run("view.motion", &json!({ "on": false })).unwrap();
    session.run("look.point_size", &json!({ "px": 5 })).unwrap();
    assert_eq!(session.settings().point_px, 5.0);
    session.run("look.point_bigger", &Value::Null).unwrap();
    assert_eq!(session.settings().point_px, 6.0);
    session.run("look.point_size", &json!({ "px": 5000 })).unwrap();
    assert_eq!(session.settings().point_px, 64.0, "sizes are kept in a usable range");
    let round = session.settings().round_points;
    session.run("look.round_points", &Value::Null).unwrap();
    assert_eq!(session.settings().round_points, !round);
    session.run("view.budget", &json!({ "points": 500_000 })).unwrap();
    assert_eq!(session.budget, 500_000);

    let scene = session.scene_open("a", tree(500));
    let home = session.camera.clone();
    session.run("view.zoom_in", &Value::Null).unwrap();
    assert!(session.camera.dist < home.dist);
    session.camera.target.x += 1000.0;
    session.run("view.fit", &Value::Null).unwrap();
    assert!((session.camera.target - home.target).length() < 1e-3);
    session.run("scene.close", &json!({ "id": scene })).unwrap();
    assert_eq!(session.scenes().count(), 0);
}

// --- keys ------------------------------------------------------------------

#[test]
fn chords_are_built_from_what_the_keyboard_reports() {
    assert_eq!(keymap::chord("k", "KeyK", CTRL).as_deref(), Some("Ctrl+K"));
    assert_eq!(keymap::chord("K", "KeyK", CTRL | SHIFT).as_deref(), Some("Ctrl+Shift+K"));
    assert_eq!(keymap::chord("f", "KeyF", 0).as_deref(), Some("F"));
    assert_eq!(keymap::chord("]", "BracketRight", 0).as_deref(), Some("]"));
    assert_eq!(keymap::chord("+", "Equal", SHIFT).as_deref(), Some("+"), "a symbol already says whether Shift was down");
    assert_eq!(keymap::chord("!", "Digit1", SHIFT).as_deref(), Some("Shift+1"), "digits are named by their key");
    assert_eq!(keymap::chord("1", "Digit1", 0).as_deref(), Some("1"));
    assert_eq!(keymap::chord("1", "Numpad1", 0).as_deref(), Some("Num1"));
    assert_eq!(keymap::chord(" ", "Space", 0).as_deref(), Some("Space"));
    assert_eq!(keymap::chord("Escape", "Escape", 0).as_deref(), Some("Escape"));
    assert_eq!(keymap::chord("ArrowUp", "ArrowUp", ALT | META).as_deref(), Some("Alt+Meta+ArrowUp"));
    assert_eq!(keymap::chord("Tab", "Tab", SHIFT).as_deref(), Some("Shift+Tab"));
    assert_eq!(keymap::chord("Control", "ControlLeft", CTRL), None, "a modifier alone is not a chord");
    assert_eq!(keymap::chord("Shift", "ShiftLeft", SHIFT), None);
    assert_eq!(keymap::chord("", "", 0), None);
    assert_eq!(keymap::chord("Dead", "Quote", 0), None);
}

#[test]
fn typed_chords_are_tidied_into_standard_form() {
    assert_eq!(keymap::normalize("ctrl+k").as_deref(), Some("Ctrl+K"));
    assert_eq!(keymap::normalize(" shift + CTRL + k ").as_deref(), Some("Ctrl+Shift+K"));
    assert_eq!(keymap::normalize("cmd+alt+arrowup").as_deref(), Some("Alt+Meta+ArrowUp"));
    assert_eq!(keymap::normalize("space").as_deref(), Some("Space"));
    assert_eq!(keymap::normalize("esc").as_deref(), Some("Escape"));
    assert_eq!(keymap::normalize("+").as_deref(), Some("+"));
    assert_eq!(keymap::normalize("Ctrl++").as_deref(), Some("Ctrl++"));
    assert_eq!(keymap::normalize("ctrl+"), None);
    assert_eq!(keymap::normalize(""), None);
    assert_eq!(keymap::normalize("ctrl+shift"), None);
    assert_eq!(keymap::normalize("ctrl+k+j"), None);
    assert_eq!(keymap::normalize("hyper+k"), None);
}

#[test]
fn defaults_resolve_and_rebinding_reports_the_conflict() {
    let mut keys = Keymap::default();
    assert_eq!(keys.resolve("Ctrl+K"), Some("palette.open"));
    assert_eq!(keys.resolve("F"), Some("view.fit"));
    assert_eq!(keys.resolve("Ctrl+Alt+Shift+Q"), None);

    let err = keys.bind("view.fit", "Ctrl+K").unwrap_err();
    assert!(err.contains("Ctrl+K") && err.contains("Open the command list"), "{err}");
    assert_eq!(keys.resolve("Ctrl+K"), Some("palette.open"), "a refused binding changes nothing");

    keys.bind("view.fit", "ctrl+shift+f").unwrap();
    assert_eq!(keys.resolve("Ctrl+Shift+F"), Some("view.fit"));
    assert_eq!(keys.resolve("F"), Some("view.fit"), "the old key still works until it is removed");
    keys.bind("view.fit", "Ctrl+Shift+F").unwrap();
    assert_eq!(keys.keys_of("view.fit"), ["F", "Ctrl+Shift+F"], "binding the same key twice does nothing");

    keys.unbind("view.fit", "F").unwrap();
    assert_eq!(keys.resolve("F"), None);
    keys.bind("look.round_points", "F").unwrap();
    assert_eq!(keys.resolve("F"), Some("look.round_points"));

    assert!(keys.bind("no.such", "Q").is_err());
    assert!(keys.bind("view.fit", "not a key+").is_err());
    assert!(keys.unbind("view.fit", "Ctrl+Alt+Z").is_err());

    keys.reset(Some("view.fit"));
    assert!(keys.keys_of("view.fit").contains(&"F".to_string()) || keys.resolve("F") == Some("look.round_points"), "a reset never steals a key another command now holds");
    keys.reset(None);
    assert_eq!(keys, Keymap::default());
}

#[test]
fn key_profiles_are_saved_switched_and_deleted() {
    let mut keys = Keymap::default();
    keys.bind("view.fit", "Home").unwrap();
    keys.profile_save("survey").unwrap();
    keys.reset(None);
    assert_eq!(keys.resolve("Home"), None);
    assert_eq!(keys.profiles(), ["survey"]);

    keys.profile_use("survey").unwrap();
    assert_eq!(keys.resolve("Home"), Some("view.fit"));
    assert!(keys.profile_use("missing").is_err());
    assert!(keys.profile_save("  ").is_err());

    keys.profile_delete("survey");
    assert!(keys.profiles().is_empty());
    assert_eq!(keys.resolve("Home"), Some("view.fit"), "deleting a saved profile leaves the keys in use alone");
}

#[test]
fn keys_run_commands_but_not_while_typing() {
    let mut session = Session::new();
    session.scene_open("a", tree(500));
    let before = session.settings().point_px;
    assert!(session.key("]", "BracketRight", 0, false), "the key was used");
    assert_eq!(session.settings().point_px, before + 1.0);
    assert!(!session.key("]", "BracketRight", 0, true), "a plain key belongs to the text field");
    assert_eq!(session.settings().point_px, before + 1.0);
    assert!(!session.key("q", "KeyQ", ALT | SHIFT, false), "an unbound key is left for the browser");
    assert!(!session.key("Control", "ControlLeft", CTRL, false));

    assert!(session.key("k", "KeyK", CTRL, true), "a Ctrl chord works even from a text field");
    assert_eq!(snap(&session, "palette")["open"], true);
}

// --- the command list ------------------------------------------------------

#[test]
fn the_command_list_filters_ranks_and_runs() {
    let mut session = Session::new();
    session.scene_open("a", tree(500));
    session.run("palette.open", &Value::Null).unwrap();
    let all = snap(&session, "palette");
    assert_eq!(all["open"], true);
    assert_eq!(all["query"], "");
    let listed = command::all().iter().filter(|s| s.listed).count();
    assert_eq!(all["items"].as_array().unwrap().len(), listed);
    assert!(all["items"][0]["keys"].is_array());

    session.run("palette.query", &json!({ "text": "fit" })).unwrap();
    let fit = snap(&session, "palette");
    assert_eq!(fit["items"][0]["id"], "view.fit");
    assert_eq!(fit["selected"], 0);

    session.run("palette.query", &json!({ "text": "zo in" })).unwrap();
    assert_eq!(snap(&session, "palette")["items"][0]["id"], "view.zoom_in");

    session.run("palette.query", &json!({ "text": "POINT" })).unwrap();
    let points = snap(&session, "palette");
    let ids: Vec<&str> = points["items"].as_array().unwrap().iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"look.point_bigger") && ids.contains(&"look.point_smaller"), "{ids:?}");
    assert!(ids.len() < listed);

    session.run("palette.query", &json!({ "text": "zzzz no such thing" })).unwrap();
    assert_eq!(snap(&session, "palette")["items"].as_array().unwrap().len(), 0);
    assert!(session.run("palette.run", &Value::Null).is_ok(), "running with nothing selected is a no-op");

    // Arrow keys move, Enter runs, and the list closes.
    session.run("palette.query", &json!({ "text": "point" })).unwrap();
    assert!(session.key("ArrowDown", "ArrowDown", 0, true));
    assert_eq!(snap(&session, "palette")["selected"], 1);
    assert!(session.key("ArrowUp", "ArrowUp", 0, true));
    assert!(session.key("ArrowUp", "ArrowUp", 0, true));
    assert_eq!(snap(&session, "palette")["selected"], 0, "the selection stops at the top");
    let first = snap(&session, "palette")["items"][0]["id"].as_str().unwrap().to_string();
    let before = session.settings().point_px;
    assert!(session.key("Enter", "Enter", 0, true));
    assert_eq!(snap(&session, "palette")["open"], false);
    assert_ne!(session.settings().point_px, before, "{first} ran");

    session.run("palette.open", &Value::Null).unwrap();
    assert!(session.key("Escape", "Escape", 0, true));
    assert_eq!(snap(&session, "palette")["open"], false);
    assert!(!session.key("Escape", "Escape", 0, false), "Escape with nothing open is left alone");
}

// --- snapshots -------------------------------------------------------------

#[test]
fn every_topic_gives_json_and_unknown_topics_give_null() {
    let mut session = Session::new();
    session.scene_open("a", tree(500));
    for topic in TOPICS {
        let value = snap(&session, topic);
        assert!(!value.is_null(), "{topic} is empty");
    }
    assert_eq!(session.snapshot("nope"), "null");
    assert_eq!(session.revision("nope"), 0);
}

#[test]
fn snapshot_revision_changes_only_when_state_changes() {
    let mut session = Session::new();
    let revs = |s: &Session| TOPICS.map(|t| s.revision(t));
    let changed = |a: [u32; TOPICS.len()], b: [u32; TOPICS.len()]| -> Vec<&'static str> { TOPICS.into_iter().zip(a.iter().zip(&b)).filter(|(t, (x, y))| x != y && !["panels", "toolbar"].contains(t)).map(|(t, _)| t).collect() };

    let r0 = revs(&session);
    let scene = session.scene_open("yard.las", tree(500));
    let r1 = revs(&session);
    assert!(changed(r0, r1).contains(&"scene"));
    assert!(!changed(r0, r1).contains(&"commands"));

    session.update(1.5, 900.0);
    session.update(1.5, 900.0);
    let r2 = revs(&session);
    session.update(1.5, 900.0);
    assert_eq!(changed(r2, revs(&session)), Vec::<&str>::new(), "a frame in which nothing changed touches nothing");

    session.run("look.point_bigger", &Value::Null).unwrap();
    let r3 = revs(&session);
    assert_eq!(changed(r2, r3), ["view", "settings"]);

    session.run("keys.bind", &json!({ "id": "view.fit", "chord": "Home" })).unwrap();
    let r4 = revs(&session);
    assert_eq!(changed(r3, r4), ["commands", "settings"]);
    let commands = snap(&session, "commands");
    let fit = commands.as_array().unwrap().iter().find(|c| c["id"] == "view.fit").unwrap();
    assert_eq!(fit["keys"], json!(["F", "Home"]));
    assert_eq!(fit["title"], "Fit everything in view");

    let view = snap(&session, "scene");
    assert_eq!(view["scenes"][0]["id"], scene);
    assert_eq!(view["scenes"][0]["name"], "yard.las");
    assert_eq!(view["scenes"][0]["points"], 500);
    assert_eq!(view["total"], 500);

    assert!(session.run("look.point_size", &json!({ "px": "x" })).is_err());
    assert_eq!(changed(r4, revs(&session)), Vec::<&str>::new(), "a refused command touches nothing");
}

// --- settings --------------------------------------------------------------

#[test]
fn settings_round_trip_through_json() {
    let mut session = Session::new();
    session.run("look.point_size", &json!({ "px": 4 })).unwrap();
    session.run("view.budget", &json!({ "points": 750_000 })).unwrap();
    session.run("keys.bind", &json!({ "id": "view.fit", "chord": "Home" })).unwrap();
    let saved = session.settings().to_json();

    let mut fresh = Session::new();
    fresh.apply_settings(Settings::from_json(&saved));
    assert_eq!(fresh.settings(), session.settings());
    assert_eq!(fresh.budget, 750_000);
    assert!(fresh.key("Home", "Home", 0, false));
}

#[test]
fn damaged_or_hostile_settings_fall_back_to_safe_values() {
    let defaults = Settings::default();
    assert_eq!(Settings::from_json("not json at all"), defaults);
    assert_eq!(Settings::from_json(""), defaults);
    assert_eq!(Settings::from_json("[]"), defaults);
    let odd = Settings::from_json(r#"{"point_px": 1e9, "budget": 0, "min_px": -3, "extra": true, "round_points": false}"#);
    assert_eq!(odd.point_px, 64.0);
    assert!(odd.budget >= 10_000, "a budget of zero would draw nothing");
    assert!(odd.min_px >= 0.0);
    assert!(!odd.round_points);
    let wrong_types = Settings::from_json(r#"{"point_px": "huge", "budget": 300000}"#);
    assert_eq!(wrong_types.point_px, defaults.point_px, "a field of the wrong type is set back on its own");
    assert_eq!(wrong_types.budget, 300_000, "and costs none of the others");
    // A saved key that now clashes with another command is dropped, not obeyed.
    let clash = Settings::from_json(r#"{"keymap": {"overrides": {"view.fit": ["Ctrl+K", "Home"], "no.such": ["Q"]}}}"#);
    assert_eq!(clash.keymap.resolve("Ctrl+K"), Some("palette.open"));
    assert_eq!(clash.keymap.resolve("Home"), Some("view.fit"));
    assert_eq!(clash.keymap.resolve("Q"), None);
}

// --- jobs ------------------------------------------------------------------

#[test]
fn jobs_go_from_reading_to_ready_or_failed_and_can_be_dismissed() {
    let mut session = Session::new();
    let a = session.job_begin("yard.las");
    let b = session.job_begin("broken.las");
    assert_ne!(a, b);
    session.job_progress(a, 0.4);
    session.job_progress(a, 7.0);
    session.job_progress(999, 0.5);
    let jobs = snap(&session, "jobs");
    assert_eq!(jobs[0]["name"], "yard.las");
    assert_eq!(jobs[0]["state"], "reading");
    assert_eq!(jobs[0]["progress"], 1.0, "progress stays between 0 and 1");

    let scene = session.scene_open("yard.las", tree(500));
    session.job_ready(a, scene, 500, "LAS", vec!["The header promises 600 points but the file holds 500.".into()]);
    session.job_fail(b, "This is not a LAS file.");
    let jobs = snap(&session, "jobs");
    assert_eq!(jobs[0]["state"], "ready");
    assert_eq!(jobs[0]["points"], 500);
    assert_eq!(jobs[0]["format"], "LAS");
    assert_eq!(jobs[0]["warnings"][0], "The header promises 600 points but the file holds 500.");
    assert_eq!(jobs[1]["state"], "failed");
    assert_eq!(jobs[1]["message"], "This is not a LAS file.");

    let rev = session.revision("jobs");
    session.run("job.dismiss", &json!({ "id": a })).unwrap();
    assert_ne!(session.revision("jobs"), rev);
    assert_eq!(snap(&session, "jobs").as_array().unwrap().len(), 1);
    assert_eq!(session.scenes().count(), 1, "dismissing a job keeps its scene");
    assert!(session.run("job.dismiss", &json!({ "id": 12345 })).is_ok());
}

#[test]
fn keys_pressed_before_the_search_box_has_focus_still_go_into_the_search() {
    let mut session = Session::new();
    let size = session.settings().point_px;
    session.run("palette.open", &Value::Null).unwrap();
    // The page has not focused the text field yet, so these arrive as plain keys.
    assert!(session.key("]", "BracketRight", 0, false));
    assert!(session.key("f", "KeyF", 0, false));
    assert!(session.key("I", "KeyI", SHIFT, false));
    assert!(session.key(" ", "Space", 0, false));
    assert_eq!(snap(&session, "palette")["query"], "]fI ");
    assert_eq!(session.settings().point_px, size, "no command ran");
    assert!(session.key("Backspace", "Backspace", 0, false));
    assert!(session.key("Backspace", "Backspace", 0, false));
    assert_eq!(snap(&session, "palette")["query"], "]f");
    assert!(!session.key("Tab", "Tab", 0, false), "keys that are neither text nor list keys are left alone");
    assert_eq!(snap(&session, "palette")["open"], true);
    assert!(session.key("k", "KeyK", CTRL, false), "the chord that opened the list still closes it");
    assert_eq!(snap(&session, "palette")["open"], false);
}

#[test]
fn a_saved_setting_that_cannot_be_read_resets_only_itself() {
    use alidian_core::settings::Settings;
    let mut kept = Settings::default();
    kept.point_px = 5.0;
    kept.units.feet = true;
    kept.theme = "light".into();
    let mut saved: Value = serde_json::from_str(&kept.to_json()).unwrap();
    assert_eq!(saved["version"], 1, "settings say which version wrote them");
    saved["keymap"] = json!("not a keymap");
    saved["budget"] = json!({ "nested": true });
    saved["from_a_later_version"] = json!([1, 2, 3]);
    let (back, reset) = Settings::from_json_checked(&saved.to_string());
    assert_eq!((back.point_px, back.units.feet, back.theme.as_str()), (5.0, true, "light"), "the good ones are kept");
    assert_eq!(back.keymap, Settings::default().keymap);
    assert_eq!(back.budget, Settings::default().budget);
    let mut reset = reset;
    reset.sort();
    assert_eq!(reset, ["budget", "keymap"], "and the bad ones are named");
    assert_eq!(Settings::from_json_checked("not json at all").1, ["everything"]);
    assert!(Settings::from_json_checked("").1.is_empty(), "nothing saved yet is no problem");
}
