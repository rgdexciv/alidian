//! Project tabs, from the engine's side: each tab is a whole project, what is
//! the user's own is the same in all of them, agents stay in their own tab,
//! and nothing is lost by switching.

use super::*;
use crate::io::MemSource;
use crate::octree::{self, BuildOpts};
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

fn ws() -> Workspace {
    let mut w = Workspace::new();
    w.seed(7, 9);
    w.session.resize(W, H);
    w.session.min_px = 0.0;
    w.run("view.motion", &json!({ "on": false })).unwrap();
    w
}

/// A square of points 10 m wide with its corner at `at`, opened in the project in `session`, every part loaded.
fn cloud(w: &mut Workspace, name: &str, at: [f64; 3]) -> u32 {
    let mut points = Vec::new();
    for y in 0..11 {
        for x in 0..11 {
            points.push([at[0] + f64::from(x), at[1] + f64::from(y), at[2]]);
        }
    }
    let mut src = MemSource::new(points);
    let built = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap();
    let s = &mut w.session;
    let scene = s.scene_open(name, built.tree.clone());
    for _ in 0..100 {
        s.update(W / H, H);
        let wanted: Vec<(u32, u32)> = s.node_wanted().into_iter().filter(|(sc, _)| *sc == scene).collect();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    scene
}

fn tabs(w: &Workspace) -> Value {
    serde_json::from_str(&w.tabs_snapshot()).unwrap()
}

fn names(w: &Workspace) -> Vec<String> {
    tabs(w)["tabs"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

fn draw_line(w: &mut Workspace, x: f64) -> String {
    let made = w.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [[x, 0.0, 0.0], [x + 5.0, 0.0, 0.0]] } })).unwrap();
    made["id"].as_str().unwrap().to_string()
}

fn objects(s: &Session) -> usize {
    s.drawing.objects.len()
}

fn call(w: &mut Workspace, agent: &str, tool: &str, args: Value) -> Value {
    serde_json::from_str(&w.agent_call(tool, &args.to_string(), agent, "")).unwrap()
}

/// A call from one connection of alidian-mcp (`who`).
fn call_as(w: &mut Workspace, agent: &str, who: &str, tool: &str, args: Value) -> Value {
    serde_json::from_str(&w.agent_call(tool, &args.to_string(), agent, who)).unwrap()
}

fn allow(w: &mut Workspace, level: &str) {
    w.run("agents.allow", &json!({ "on": true })).unwrap();
    w.run("agents.level", &json!({ "level": level })).unwrap();
    w.agent_connected(vec!["Claude".into()]);
}

/// Let `ms` pass in frames.
fn wait(w: &mut Workspace, ms: f32) {
    let mut left = ms;
    while left > 0.0 {
        let dt = left.min(50.0);
        w.session.advance(dt);
        w.session.update(W / H, H);
        w.tick(dt, W / H, H);
        left -= dt;
    }
}

#[test]
fn it_starts_with_one_empty_project_and_opens_up_to_six() {
    let mut w = ws();
    assert_eq!(names(&w), ["Project 1"]);
    assert_eq!(tabs(&w)["tabs"][0]["dirty"], false);
    let made = w.run("project.new", &Value::Null).unwrap();
    assert_eq!(made["id"], 2);
    assert_eq!(w.front(), 2, "the new project comes in front");
    assert_eq!(names(&w), ["Project 1", "Project 2"]);
    for _ in 0..4 {
        w.run("project.new", &Value::Null).unwrap();
    }
    let why = w.run("project.new", &Value::Null).unwrap_err();
    assert!(why.contains("6 projects"), "{why}");
    assert_eq!(tabs(&w)["can_add"], false);
}

#[test]
fn each_tab_is_a_whole_project_and_switching_loses_nothing() {
    let mut w = ws();
    cloud(&mut w, "bridge.las", [0.0, 0.0, 0.0]);
    let line = draw_line(&mut w, 1.0);
    draw_line(&mut w, 2.0);
    w.run("edit.undo", &Value::Null).unwrap();
    w.run("units.set", &json!({ "length": "ft" })).ok();
    let camera = w.session.camera.clone();
    w.run("project.new", &Value::Null).unwrap();
    assert_eq!(objects(&w.session), 0, "the new project has nothing drawn");
    assert_eq!(w.session.scenes().count(), 0, "and no cloud");
    cloud(&mut w, "stadium.las", [637_000.0, 851_000.0, 400.0]);
    draw_line(&mut w, 637_001.0);
    assert_eq!(names(&w), ["bridge", "stadium"], "each is named after its cloud");
    // Back: everything as it was left, the undone step still to be done again.
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    assert_eq!(w.front(), 1);
    assert_eq!(objects(&w.session), 1);
    assert!(w.session.drawing.objects.get(&crate::draw::ObjectId(line)).is_some());
    assert_eq!(w.session.camera, camera, "the view is where it was");
    w.run("edit.redo", &Value::Null).unwrap();
    assert_eq!(objects(&w.session), 2, "the history came along");
    assert_eq!(w.session.scenes().next().unwrap().1.name, "bridge.las");
    // The other project's cloud is its own, at full precision: it is the zero of its own project.
    w.run("project.next", &Value::Null).unwrap();
    assert_eq!(w.session.origin()[0], 637_000.0);
    assert_eq!(objects(&w.session), 1);
}

#[test]
fn ids_made_in_two_projects_never_clash() {
    let mut w = ws();
    let a = draw_line(&mut w, 1.0);
    w.run("project.new", &Value::Null).unwrap();
    let b = draw_line(&mut w, 1.0);
    assert_ne!(a, b);
    assert_ne!(a.split('-').next(), b.split('-').next(), "each project's ids start their own way");
}

#[test]
fn what_is_the_users_own_is_the_same_in_every_tab() {
    let mut w = ws();
    w.run("project.new", &Value::Null).unwrap();
    // In tab 2: the user's own, and this project's look.
    w.run("look.theme", &json!({ "name": "light" })).unwrap();
    w.run("who.set", &json!({ "name": "Rey" })).ok();
    w.run("look.point_size", &json!({ "px": 5 })).unwrap();
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    assert_eq!(w.session.theme, "light", "the theme is the user's");
    assert_eq!(w.session.point_px(), 2.0, "the point size is the project's");
    w.run("project.switch", &json!({ "id": 2 })).unwrap();
    assert_eq!(w.session.point_px(), 5.0);
    // A new project starts looking like the one in front.
    w.run("project.new", &Value::Null).unwrap();
    assert_eq!(w.session.point_px(), 5.0);
    assert_eq!(w.session.theme, "light");
}

#[test]
fn every_topic_reads_anew_when_another_project_comes_in_front() {
    let mut w = ws();
    w.run("project.new", &Value::Null).unwrap();
    let before: Vec<u32> = crate::ui::TOPICS.iter().map(|t| w.revision(t)).collect();
    let strip = w.revision("tabs");
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    for (topic, was) in crate::ui::TOPICS.iter().zip(before) {
        assert_ne!(w.revision(topic), was, "{topic}");
    }
    assert_ne!(w.revision("tabs"), strip, "the strip shows another tab in front");
    assert_eq!(w.snapshot("tabs"), w.tabs_snapshot());
}

#[test]
fn entering_a_project_works_in_it_and_leaving_puts_the_front_back() {
    let mut w = ws();
    let line = draw_line(&mut w, 1.0);
    w.run("project.new", &Value::Null).unwrap();
    assert!(w.enter(1));
    assert_eq!((w.at(), w.front()), (1, 2));
    assert_eq!(objects(&w.session), 1);
    w.session.run("draw.select", &json!({ "id": line })).unwrap();
    // Entered again from within, and out again.
    assert!(w.enter(2));
    assert_eq!(objects(&w.session), 0);
    w.leave();
    assert_eq!(w.at(), 1);
    w.leave();
    assert_eq!((w.at(), w.front()), (2, 2));
    assert_eq!(objects(&w.session), 0);
    assert!(!w.enter(9), "no such project");
    assert_eq!(w.at(), 2, "nothing changed");
    // Tabs do not change while a project is entered.
    w.enter(1);
    assert!(w.run("project.switch", &json!({ "id": 1 })).is_err());
    w.leave();
}

#[test]
fn a_project_with_unsaved_changes_shows_it_and_asks_before_closing() {
    let mut w = ws();
    draw_line(&mut w, 1.0);
    wait(&mut w, 600.0);
    assert_eq!(tabs(&w)["tabs"][0]["dirty"], true);
    let asked = w.run("project.close", &Value::Null).unwrap();
    assert_eq!(asked["asked"], true);
    assert_eq!(tabs(&w)["confirm"]["id"], 1);
    assert_eq!(w.tab_ids(), [1], "still open");
    w.run("project.close_cancel", &Value::Null).unwrap();
    assert!(tabs(&w)["confirm"].is_null());
    // Saved to a file: no mark, and it closes without a question.
    w.project_saved("job.alidian");
    assert_eq!(tabs(&w)["tabs"][0]["dirty"], false);
    draw_line(&mut w, 2.0);
    w.run("project.close", &json!({ "force": true })).unwrap();
    // The last project closes into an empty one.
    assert_eq!(w.tab_ids().len(), 1);
    assert_ne!(w.front(), 1);
    assert_eq!(objects(&w.session), 0);
    assert_eq!(w.take_closed_tabs(), [1]);
    assert!(w.take_closed_tabs().is_empty());
}

#[test]
fn closing_the_tab_in_front_brings_its_neighbour() {
    let mut w = ws();
    for _ in 0..2 {
        w.run("project.new", &Value::Null).unwrap();
    }
    w.run("project.switch", &json!({ "id": 2 })).unwrap();
    w.run("project.close", &Value::Null).unwrap();
    assert_eq!(w.tab_ids(), [1, 3]);
    assert_eq!(w.front(), 3, "the tab after it");
    w.run("project.close", &Value::Null).unwrap();
    assert_eq!(w.front(), 1, "or the one before");
    // A tab behind closes without the front changing.
    w.run("project.new", &Value::Null).unwrap();
    w.run("project.close", &json!({ "id": 1 })).unwrap();
    assert_eq!(w.tab_ids(), [4]);
    assert_eq!(w.front(), 4);
}

#[test]
fn tabs_are_named_moved_and_reached_by_keys() {
    let mut w = ws();
    w.run("project.new", &Value::Null).unwrap();
    w.run("project.new", &Value::Null).unwrap();
    w.run("project.rename", &json!({ "name": "  North   bank  " })).unwrap();
    assert_eq!(names(&w), ["Project 1", "Project 2", "North bank"]);
    w.run("project.rename", &json!({ "id": 3, "name": "" })).unwrap();
    assert_eq!(names(&w)[2], "Project 3", "an empty name is the automatic one again");
    w.run("project.move", &json!({ "id": 3, "to": 0 })).unwrap();
    assert_eq!(w.tab_ids(), [3, 1, 2]);
    // Alt+Shift+2 is the second tab along the strip, through the keymap.
    assert!(w.key("2", "Digit2", crate::keymap::ALT | crate::keymap::SHIFT, false));
    assert_eq!(w.front(), 1);
    assert!(w.key("6", "Digit6", crate::keymap::ALT | crate::keymap::SHIFT, false));
    assert_eq!(w.front(), 1, "there is no sixth tab");
    let status: Value = serde_json::from_str(&w.session.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("no tab 6"), "{status}");
    w.run("project.previous", &Value::Null).unwrap();
    assert_eq!(w.front(), 3);
    w.run("project.previous", &Value::Null).unwrap();
    assert_eq!(w.front(), 2, "round the end");
}

#[test]
fn a_project_file_opens_in_the_empty_tab_or_one_of_its_own() {
    let mut w = ws();
    draw_line(&mut w, 1.0);
    let file = w.session.project_json();
    // A workspace of its own for opening it.
    let mut w = ws();
    assert!(w.project_open(&file, "bridge survey.alidian"));
    assert_eq!(w.tab_ids(), [1], "the empty tab takes it");
    assert_eq!(names(&w), ["bridge survey"]);
    assert_eq!(objects(&w.session), 1);
    assert_eq!(tabs(&w)["tabs"][0]["dirty"], false, "just opened: nothing unsaved");
    // The same file again: brought in front, not opened twice.
    w.run("project.new", &Value::Null).unwrap();
    draw_line(&mut w, 3.0);
    assert!(w.project_open(&file, "bridge survey.alidian"));
    assert_eq!(w.tab_ids().len(), 2);
    assert_eq!(w.front(), 1);
    // Changed since it was opened, the same file opens again beside it: the work is kept.
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    draw_line(&mut w, 7.0);
    assert!(w.project_open(&file, "bridge survey.alidian"));
    assert_eq!(w.tab_ids().len(), 3);
    assert_eq!(objects(&w.session), 1, "the saved version");
    assert_eq!(objects(w.session_of(1).unwrap()), 2, "the work beside it is kept");
    w.run("project.close", &json!({ "force": true })).unwrap();
    w.run("project.switch", &json!({ "id": 2 })).unwrap();
    // Another file opens in a tab of its own, beside what is open.
    let mut other = ws();
    draw_line(&mut other, 9.0);
    draw_line(&mut other, 10.0);
    let second = other.session.project_json();
    assert!(w.project_open(&second, "stadium.alidian"));
    assert_eq!(names(&w), ["bridge survey", "Project 2", "stadium"]);
    assert_eq!(objects(&w.session), 2);
    // A file that cannot be read leaves no tab behind and says why.
    assert!(!w.project_open("not a project", "bad.alidian"));
    assert_eq!(w.tab_ids().len(), 3);
    assert_eq!(w.front(), 4, "ids are never given twice: the stadium tab is the fourth made");
    assert_eq!(w.take_closed_tabs(), [3], "only the tab closed by hand");
}

#[test]
fn an_agent_stays_in_its_own_tab_when_the_user_switches() {
    let mut w = ws();
    allow(&mut w, "work");
    let state = call(&mut w, "Claude", "state", json!({}));
    assert_eq!(state["value"]["project"]["id"], 1);
    assert_eq!(state["value"]["projects"].as_array().unwrap().len(), 1);
    // The user opens another project and works there.
    w.run("project.new", &Value::Null).unwrap();
    draw_line(&mut w, 50.0);
    let made = call(&mut w, "Claude", "run", json!({ "id": "draw.add", "args": { "shape": { "kind": "polyline", "points": [[0, 0, 0], [5, 0, 0]] } } }));
    assert_eq!(made["ok"], true, "{made}");
    assert_eq!((w.front(), w.at()), (2, 2), "the user's tab is still in front");
    assert_eq!(objects(&w.session), 1, "the agent's line is not in the user's project");
    assert_eq!(objects(w.session_of(1).unwrap()), 1, "it is in the agent's");
    // The strip shows the agent at work in its tab.
    let strip = tabs(&w);
    assert_eq!(strip["tabs"][0]["agent"]["name"], "Claude");
    assert_eq!(strip["tabs"][0]["agent"]["busy"], true);
    assert!(strip["tabs"][1]["agent"].is_null());
    // A call the page finishes says which project it is for.
    let look = call(&mut w, "Claude", "look", json!({}));
    assert_eq!(look["value"]["project"], 1, "{look}");
    // Nothing of the agent's work is shown in a tab behind.
    assert!(w.session_of(1).unwrap().show.effects.is_empty());
}

#[test]
fn an_agent_moves_between_tabs_only_by_the_tabs_own_commands() {
    let mut w = ws();
    allow(&mut w, "look");
    w.run("project.new", &Value::Null).unwrap();
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    // At Look only it may go to another tab, not open or close one.
    let no = call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    assert_eq!(no["ok"], false);
    assert!(no["error"].as_str().unwrap().contains("Work"), "{no}");
    let moved = call(&mut w, "Claude", "run", json!({ "id": "project.switch", "args": { "id": 2 } }));
    assert_eq!(moved["ok"], true, "{moved}");
    assert_eq!(moved["value"]["value"]["project"], 2);
    assert_eq!(w.front(), 2, "the user was looking at the agent's tab: the view goes along");
    // The user goes elsewhere; the agent's next move does not drag them.
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    w.run("agents.level", &json!({ "level": "work" })).unwrap();
    let made = call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    assert_eq!(made["ok"], true, "{made}");
    assert_eq!(w.front(), 1);
    assert_eq!(call(&mut w, "Claude", "state", json!({}))["value"]["project"]["id"], 3);
    // It may close the tab it opened, not the user's.
    let no = call(&mut w, "Claude", "run", json!({ "id": "project.close", "args": { "id": 1 } }));
    assert!(no["error"].as_str().unwrap().contains("Full control"), "{no}");
    let closed = call(&mut w, "Claude", "run", json!({ "id": "project.close" }));
    assert_eq!(closed["ok"], true, "{closed}");
    assert_eq!(w.tab_ids(), [1, 2]);
    assert_eq!(call(&mut w, "Claude", "state", json!({}))["value"]["project"]["id"], 1, "it is where the user is now");
    // Unsaved work is never thrown away below Full control, even in a tab of its own.
    call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    call(&mut w, "Claude", "run", json!({ "id": "draw.add", "args": { "shape": { "kind": "polyline", "points": [[0, 0, 0], [5, 0, 0]] } } }));
    let kept = call(&mut w, "Claude", "run", json!({ "id": "project.close", "args": { "force": true } }));
    assert!(kept["error"].as_str().unwrap().contains("Full control"), "{kept}");
    assert_eq!(w.tab_ids().len(), 3);
    w.run("agents.level", &json!({ "level": "full" })).unwrap();
    let gone = call(&mut w, "Claude", "run", json!({ "id": "project.close", "args": { "force": true } }));
    assert_eq!(gone["ok"], true, "{gone}");
    w.run("agents.level", &json!({ "level": "work" })).unwrap();
    // Its steps are listed.
    let steps = w.session.agents.steps.iter().filter(|r| r.what.starts_with("run project.")).count();
    assert!(steps >= 1);
    let bad = call(&mut w, "Claude", "run", json!({ "id": "project.switch", "args": { "id": 77 } }));
    assert_eq!(bad["ok"], false);
}

#[test]
fn stop_and_the_level_reach_an_agent_in_a_tab_behind_at_once() {
    let mut w = ws();
    allow(&mut w, "work");
    call(&mut w, "Claude", "state", json!({}));
    w.run("project.new", &Value::Null).unwrap();
    w.run("agents.stop", &Value::Null).unwrap();
    let stopped = call(&mut w, "Claude", "run", json!({ "id": "view.top" }));
    assert!(stopped["error"].as_str().unwrap().contains("Stopped"), "{stopped}");
    w.run("agents.resume", &Value::Null).unwrap();
    w.run("agents.level", &json!({ "level": "look" })).unwrap();
    let held = call(&mut w, "Claude", "run", json!({ "id": "draw.add", "args": { "shape": { "kind": "polyline", "points": [[0, 0, 0], [5, 0, 0]] } } }));
    assert!(held["error"].as_str().unwrap().contains("Look only"), "{held}");
    w.run("agents.allow", &json!({ "on": false })).unwrap();
    assert!(call(&mut w, "Claude", "state", json!({}))["error"].as_str().unwrap().contains("Allow agents"));
}

#[test]
fn tabs_are_kept_and_come_back() {
    let mut w = ws();
    cloud(&mut w, "bridge.las", [0.0, 0.0, 0.0]);
    draw_line(&mut w, 1.0);
    w.run("look.point_size", &json!({ "px": 6 })).unwrap();
    w.run("project.new", &Value::Null).unwrap();
    w.run("project.rename", &json!({ "name": "Stadium" })).unwrap();
    draw_line(&mut w, 2.0);
    draw_line(&mut w, 3.0);
    assert!(w.keep_wanted().is_empty(), "not while it is still changing");
    wait(&mut w, 600.0);
    let mut wanted = w.keep_wanted();
    wanted.sort_unstable();
    assert_eq!(wanted, [1, 2]);
    let kept: Vec<String> = wanted.iter().map(|id| w.kept(*id)).collect();
    assert!(w.keep_wanted().is_empty(), "kept");
    let list = w.tabs_kept();
    assert!(w.kept(9).is_empty());

    // Another visit.
    let mut again = ws();
    for text in &kept {
        assert!(again.tab_restore(text));
    }
    again.tabs_restored(&list);
    assert_eq!(again.tab_ids(), [1, 2]);
    assert_eq!(again.front(), 2);
    assert_eq!(names(&again), ["bridge", "Stadium"], "a tab is named after the cloud it had");
    assert_eq!(objects(&again.session), 2);
    assert_eq!(objects(again.session_of(1).unwrap()), 1);
    assert_eq!(again.session_of(1).unwrap().point_px(), 6.0, "its look came back");
    let strip = tabs(&again);
    assert_eq!(strip["tabs"][0]["wanted"], json!(["bridge.las"]), "it says which cloud to open again");
    assert_eq!(strip["tabs"][0]["dirty"], true, "what was unsaved still is");
    assert!(again.keep_wanted().is_empty(), "nothing to keep again yet");
    // A new tab gets an id no kept one has.
    assert_eq!(again.run("project.new", &Value::Null).unwrap()["id"], 3);
    assert!(!again.tab_restore("{}"));
    assert!(!again.tab_restore("not json"));
}

#[test]
fn a_tab_behind_gives_back_its_points_and_reads_them_again_in_front() {
    let mut w = ws();
    cloud(&mut w, "bridge.las", [0.0, 0.0, 0.0]);
    let held = w.session.cpu_bytes();
    assert!(held > 0);
    w.run("project.new", &Value::Null).unwrap();
    wait(&mut w, 5_000.0);
    assert_eq!(w.session_of(1).unwrap().cpu_bytes(), held, "not yet");
    wait(&mut w, SLEEP_AFTER_MS as f32);
    assert_eq!(w.session_of(1).unwrap().cpu_bytes(), 0, "given back");
    assert_eq!(w.session_of(1).unwrap().scenes().count(), 1, "its cloud is still open");
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    w.session.update(W / H, H);
    assert!(!w.session.node_wanted().is_empty(), "its parts are asked for again");
}

#[test]
fn a_tab_an_agent_works_in_keeps_its_points() {
    let mut w = ws();
    allow(&mut w, "work");
    cloud(&mut w, "bridge.las", [0.0, 0.0, 0.0]);
    let held = w.session.cpu_bytes();
    call(&mut w, "Claude", "state", json!({}));
    w.run("project.new", &Value::Null).unwrap();
    for _ in 0..4 {
        wait(&mut w, 20_000.0);
        call(&mut w, "Claude", "state", json!({}));
    }
    assert_eq!(w.session_of(1).unwrap().cpu_bytes(), held);
}

#[test]
fn a_cloud_opened_out_of_view_is_brought_into_view() {
    let mut w = ws();
    cloud(&mut w, "bridge.las", [0.0, 0.0, 0.0]);
    let before = w.session.camera.clone();
    // Far away: it is framed alone, and said to be far.
    cloud(&mut w, "stadium.las", [600_000.0, 0.0, 0.0]);
    assert_ne!(w.session.camera, before);
    assert!((w.session.camera.target.x - 600_005.0).abs() < 1.0, "{}", w.session.camera.target);
    let status: Value = serde_json::from_str(&w.session.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("600 km"), "{status}");
    // Near and out of view: framed together with what is open.
    let mut w = ws();
    cloud(&mut w, "a.las", [0.0, 0.0, 0.0]);
    cloud(&mut w, "b.las", [25.0, 0.0, 0.0]);
    assert!((w.session.camera.target.x - 17.5).abs() < 0.5, "both in view: {}", w.session.camera.target);
    // In view already: the view stays.
    let here = w.session.camera.clone();
    cloud(&mut w, "c.las", [12.0, 2.0, 0.0]);
    assert_eq!(w.session.camera, here);
}

#[test]
fn a_file_open_already_is_not_read_again() {
    let mut w = ws();
    let job = w.session.job_begin_file("bridge.las", 1234).unwrap();
    assert!(w.session.job_begin_file("bridge.las", 1234).is_none(), "while it is being read");
    let scene = cloud(&mut w, "bridge.las", [0.0, 0.0, 0.0]);
    w.session.job_ready(job, scene, 121, "LAS", Vec::new());
    assert!(w.session.job_begin_file("bridge.las", 1234).is_none(), "once it is open");
    let status: Value = serde_json::from_str(&w.session.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("open here already"), "{status}");
    assert!(w.session.job_begin_file("bridge.las", 999).is_some(), "another file of the same name");
    assert!(w.session.job_begin_file("other.las", 1234).is_some());
    // Its card dismissed, it is still known, and still has a Close button.
    w.session.run("job.dismiss", &json!({ "id": job })).unwrap();
    assert!(w.session.job_begin_file("bridge.las", 1234).is_none());
    let panels = serde_json::to_value(w.session.panels()).unwrap();
    let files = panels.as_array().unwrap().iter().find(|p| p["id"] == "files").unwrap().to_string();
    assert!(files.contains("\"testid\":\"cloud\"") && files.contains("Close bridge.las"), "{files}");
    // In another project it opens.
    w.run("project.new", &Value::Null).unwrap();
    assert!(w.session.job_begin_file("bridge.las", 1234).is_some());
}

#[test]
fn a_tab_the_user_changed_is_no_longer_the_agents_to_close() {
    let mut w = ws();
    allow(&mut w, "work");
    call(&mut w, "Claude", "state", json!({}));
    call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    assert_eq!(w.front(), 2, "the user was watching: the new tab came in front");
    // The user draws in it by a way that is not a workspace command (the pointer, say), then saves it.
    w.session.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [[0, 0, 0], [5, 0, 0]] } })).unwrap();
    w.project_saved("mine.alidian");
    let no = call(&mut w, "Claude", "run", json!({ "id": "project.close" }));
    assert!(no["error"].as_str().unwrap().contains("Full control"), "{no}");
    assert_eq!(w.tab_ids(), [1, 2]);
    // Opening a file there counts too.
    call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    w.session.job_begin("site.las");
    let no = call(&mut w, "Claude", "run", json!({ "id": "project.close" }));
    assert!(no["error"].as_str().unwrap().contains("Full control"), "{no}");
    // What the agent itself does in its tab leaves it its own.
    call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    call(&mut w, "Claude", "run", json!({ "id": "view.top" }));
    let mine = call(&mut w, "Claude", "run", json!({ "id": "project.close" }));
    assert_eq!(mine["ok"], true, "{mine}");
}

#[test]
fn work_inside_other_work_never_changes_tabs() {
    let mut w = ws();
    allow(&mut w, "full");
    w.run("project.new", &Value::Null).unwrap();
    // An agent's analysis result, or its recipe's step, running a tab command: refused, nothing queued.
    w.session.agents.acting = Some(("Claude".into(), true));
    assert!(w.session.run("project.close", &Value::Null).is_err());
    w.session.agents.acting = Some(("Rey".into(), false));
    assert!(w.session.run("project.switch", &json!({ "id": 1 })).is_err());
    w.session.agents.acting = None;
    assert!(w.session.tab_requests.is_empty());
    // The user's own runs.
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    assert_eq!(w.front(), 1);
}

#[test]
fn any_change_the_user_makes_by_the_pointer_or_a_key_marks_the_tab_theirs() {
    let mut w = ws();
    allow(&mut w, "work");
    call(&mut w, "Claude", "state", json!({}));
    call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    assert!(!w.session.agents.user_changed, "an agent's new tab starts its own");
    // A change through the workspace's user entry (as the pointer and imports come in).
    w.user(|s| {
        s.run("measure.add", &json!({ "kind": "distance", "points": [[0, 0, 0], [3, 4, 0]] })).unwrap();
    });
    assert!(w.session.agents.user_changed);
    let no = call(&mut w, "Claude", "run", json!({ "id": "project.close" }));
    assert!(no["error"].as_str().unwrap().contains("Full control"), "{no}");
    // The agent's own changes never mark it.
    call(&mut w, "Claude", "run", json!({ "id": "project.new" }));
    call(&mut w, "Claude", "run", json!({ "id": "measure.add", "args": { "kind": "distance", "points": [[0, 0, 0], [3, 4, 0]] } }));
    assert!(!w.session.agents.user_changed);
    // Nor does time passing (the work timer touches the work topic).
    wait(&mut w, 2_000.0);
    assert!(!w.session.agents.user_changed);
}

#[test]
fn a_project_file_opened_onto_a_fresh_cloud_is_that_clouds_work() {
    let mut source = ws();
    draw_line(&mut source, 1.0);
    let file = source.session.project_json();
    let mut w = ws();
    cloud(&mut w, "cars.las", [0.0, 0.0, 0.0]);
    assert!(w.project_open(&file, "cars.alidian"));
    assert_eq!(w.tab_ids(), [1], "the cloud's own tab takes its project");
    assert_eq!(objects(&w.session), 1);
    assert_eq!(w.session.scenes().count(), 1);
    // Undo takes the project back out.
    w.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(objects(&w.session), 0);
    // A tab with work of its own gets another tab.
    let mut w = ws();
    cloud(&mut w, "cars.las", [0.0, 0.0, 0.0]);
    draw_line(&mut w, 3.0);
    assert!(w.project_open(&file, "cars.alidian"));
    assert_eq!(w.tab_ids().len(), 2);
}

#[test]
fn two_agents_giving_the_same_name_are_still_two() {
    let mut w = ws();
    allow(&mut w, "work");
    // Two Claude sessions: both say "claude-code", each its own connection.
    let first = call_as(&mut w, "claude-code", "c0-1", "state", json!({}));
    assert_eq!(first["value"]["project"]["id"], 1);
    let made = call_as(&mut w, "claude-code", "c0-1", "run", json!({ "id": "project.new" }));
    assert_eq!(made["ok"], true, "{made}");
    assert_eq!(w.front(), 2, "the user was watching the first one's tab");
    // The second session starts where the user is now, not where the first went.
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    assert_eq!(call_as(&mut w, "claude-code", "c3-1", "state", json!({}))["value"]["project"]["id"], 1);
    assert_eq!(call_as(&mut w, "claude-code", "c0-1", "state", json!({}))["value"]["project"]["id"], 2);
    // Its tab is the first one's own; the second may not close it at Work.
    let no = call_as(&mut w, "claude-code", "c3-1", "run", json!({ "id": "project.close", "args": { "id": 2 } }));
    assert!(no["error"].as_str().unwrap().contains("Full control"), "{no}");
    let yes = call_as(&mut w, "claude-code", "c0-1", "run", json!({ "id": "project.close" }));
    assert_eq!(yes["ok"], true, "{yes}");
    // Each shows by the name it gave.
    call_as(&mut w, "claude-code", "c3-1", "run", json!({ "id": "view.top" }));
    assert_eq!(tabs(&w)["tabs"][0]["agent"]["name"], "Claude Code");
    // A connection id cannot carry anything but letters, digits and dashes.
    call_as(&mut w, "x", "c9-\"<script>", "state", json!({}));
    assert!(w.names.keys().all(|k| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == ':')));
}

#[test]
fn a_label_list_is_taken_up_from_another_project() {
    let mut w = ws();
    // Tab 1: the default list, plus one of its own.
    w.run("label.class_add", &json!({ "geometry": "box" })).unwrap();
    let mine = w.session.labels.taxonomy.classes.last().unwrap().clone();
    let kept = w.session.labels.taxonomy.classes.len();
    w.run("project.new", &Value::Null).unwrap();
    // Tab 2 starts with the default list: it lacks tab 1's own label.
    assert!(w.session.labels.taxonomy.find(&mine.id).is_none());
    wait(&mut w, 100.0);
    let panel = serde_json::to_value(w.session.panels()).unwrap();
    let labels = panel.as_array().unwrap().iter().find(|p| p["id"] == "labels").unwrap().to_string();
    assert!(labels.contains("From another project") && labels.contains("Add missing"), "{labels}");
    let said = w.run("labels.copy_from", &json!({ "id": 1, "mode": "add" })).unwrap();
    assert!(said["said"].as_str().unwrap().contains("Added 1 label"), "{said}");
    assert!(w.session.labels.taxonomy.find(&mine.id).is_some());
    assert_eq!(w.session.labels.taxonomy.classes.len(), kept);
    // Again: nothing to add.
    let said = w.run("labels.copy_from", &json!({ "id": 1 })).unwrap();
    assert!(said["said"].as_str().unwrap().contains("every label"), "{said}");
    // Replace refuses to drop a label objects here use.
    w.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": [0, 0, 1], "size": [4, 2, 1.5] }, "label": "car" })).unwrap();
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    w.run("label.class_delete", &json!({ "id": "car" })).unwrap();
    w.run("project.switch", &json!({ "id": 2 })).unwrap();
    assert!(w.session_of(1).unwrap().labels.taxonomy.find("car").is_none());
    assert!(w.run("labels.copy_from", &json!({ "id": 1, "mode": "replace" })).is_err(), "Car is in use here");
    assert!(w.session.labels.taxonomy.find("car").is_some());
    // Its own list, and a mode that is not one, are refused.
    assert!(w.run("labels.copy_from", &json!({ "id": 2 })).is_err());
    assert!(w.run("labels.copy_from", &json!({ "id": 1, "mode": "merge" })).is_err());
    // An agent adds at Work; replacing is Full control's.
    allow(&mut w, "work");
    let added = call(&mut w, "Claude", "run", json!({ "id": "labels.copy_from", "args": { "id": 1 } }));
    assert_eq!(added["ok"], true, "{added}");
    let no = call(&mut w, "Claude", "run", json!({ "id": "labels.copy_from", "args": { "id": 1, "mode": "replace" } }));
    assert!(no["error"].as_str().unwrap().contains("Full control"), "{no}");
}

#[test]
fn drawn_objects_are_copied_only_onto_a_project_of_the_same_place() {
    let mut w = ws();
    cloud(&mut w, "june.las", [0.0, 0.0, 0.0]);
    w.run("label.class_add", &json!({ "geometry": "line" })).unwrap();
    let own = w.session.labels.taxonomy.classes.last().unwrap().id.clone();
    let edge = w.run("draw.add", &json!({ "shape": { "kind": "polyline", "points": [[1, 1, 0], [9, 1, 0]] }, "label": own })).unwrap()["id"].as_str().unwrap().to_string();
    let car = w.run("draw.add", &json!({ "shape": { "kind": "cuboid", "center": [5, 5, 1], "size": [4, 2, 1.5] }, "label": "car" })).unwrap()["id"].as_str().unwrap().to_string();
    w.run("draw.select", &json!({ "id": car })).unwrap();
    // July: the same place.
    w.run("project.new", &Value::Null).unwrap();
    // No cloud there yet: refused, it cannot be checked.
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    let why = w.run("draw.copy_to", &json!({ "id": 2 })).unwrap_err();
    assert!(why.contains("cloud first"), "{why}");
    w.run("project.switch", &json!({ "id": 2 })).unwrap();
    cloud(&mut w, "july.las", [0.5, 0.0, 0.0]);
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    // The selection only.
    let said = w.run("draw.copy_to", &json!({ "id": 2 })).unwrap();
    assert!(said["said"].as_str().unwrap().contains("Copied 1 object"), "{said}");
    let july = w.session_of(2).unwrap();
    assert_eq!(july.drawing.objects.len(), 1);
    let copy = july.drawing.objects.iter().next().unwrap();
    assert_ne!(copy.id.0, car, "a fresh id of its own project");
    assert_eq!(copy.label.as_deref(), Some("car"));
    // Then everything: the label July lacked comes along.
    w.run("draw.copy_to", &json!({ "id": 2, "which": "all" })).unwrap();
    let july = w.session_of(2).unwrap();
    assert_eq!(july.drawing.objects.len(), 3);
    assert!(july.labels.taxonomy.find(&own).is_some(), "the line's label was added");
    assert!(july.drawing.objects.iter().all(|o| o.id.0 != edge && o.id.0 != car));
    // Undo in July takes the copies back, the last step first.
    w.run("project.switch", &json!({ "id": 2 })).unwrap();
    w.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(objects(&w.session), 1);
    // Another place: refused, nothing copied.
    w.run("project.new", &Value::Null).unwrap();
    cloud(&mut w, "autzen.las", [600_000.0, 0.0, 0.0]);
    w.run("project.switch", &json!({ "id": 1 })).unwrap();
    let why = w.run("draw.copy_to", &json!({ "id": 3, "which": "all" })).unwrap_err();
    assert!(why.contains("not the same place") && why.contains("600 km"), "{why}");
    assert_eq!(objects(w.session_of(3).unwrap()), 0);
    // Nothing selected, a bad which, its own tab: refused.
    w.run("draw.select_none", &Value::Null).unwrap();
    assert!(w.run("draw.copy_to", &json!({ "id": 2 })).unwrap_err().contains("Select"));
    assert!(w.run("draw.copy_to", &json!({ "id": 2, "which": "some" })).is_err());
    assert!(w.run("draw.copy_to", &json!({ "id": 1, "which": "all" })).is_err());
    // The Draw panel offers it.
    let panel = serde_json::to_value(w.session.panels()).unwrap();
    let draw = panel.as_array().unwrap().iter().find(|p| p["id"] == "draw").unwrap().to_string();
    assert!(draw.contains("Copy to another project"), "{draw}");
    // An agent copies at Work, from its own tab.
    allow(&mut w, "work");
    let done = call(&mut w, "Claude", "run", json!({ "id": "draw.copy_to", "args": { "id": 2, "which": "all" } }));
    assert_eq!(done["ok"], true, "{done}");
}

#[test]
fn closing_the_only_empty_project_does_nothing_and_numbers_are_reused() {
    let mut w = ws();
    assert_eq!(tabs(&w)["tabs"][0]["closable"], false, "nothing to close");
    for _ in 0..3 {
        w.run("project.close", &Value::Null).unwrap();
    }
    assert_eq!(w.tab_ids(), [1]);
    assert_eq!(names(&w), ["Project 1"], "the number does not climb");
    // With work in it, closing leaves an empty "Project 1" again.
    draw_line(&mut w, 1.0);
    assert_eq!(tabs(&w)["tabs"][0]["closable"], true);
    w.run("project.close", &json!({ "force": true })).unwrap();
    assert_eq!(names(&w), ["Project 1"]);
    // A new tab takes the lowest free number.
    w.run("project.new", &Value::Null).unwrap();
    w.run("project.new", &Value::Null).unwrap();
    assert_eq!(names(&w), ["Project 1", "Project 2", "Project 3"]);
    w.run("project.close", &json!({ "id": w.tab_ids()[1] })).unwrap();
    w.run("project.new", &Value::Null).unwrap();
    assert_eq!(names(&w), ["Project 1", "Project 3", "Project 2"]);
}

