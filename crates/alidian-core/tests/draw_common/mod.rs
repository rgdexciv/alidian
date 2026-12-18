//! A yard of points at survey coordinates, and pointer and key helpers,
//! shared by the drawing tests.
#![allow(dead_code)]

use alidian_core::io::MemSource;
use alidian_core::keymap::{CTRL, SHIFT};
use alidian_core::nav::{Button, PointerEvent, PointerKind};
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use glam::Vec3;
use serde_json::{json, Value};

pub const W: f32 = 1200.0;
pub const H: f32 = 800.0;
/// The south-west corner of the yard.
pub const CORNER: [f64; 3] = [512_000.0, 4_649_000.0, 100.0];

/// A place in the yard, `dx`, `dy`, `dz` metres from its corner.
pub fn at(dx: f64, dy: f64, dz: f64) -> [f64; 3] {
    [CORNER[0] + dx, CORNER[1] + dy, CORNER[2] + dz]
}

/// A flat yard 20 by 20 m, a point every metre, with a trunk of points up to
/// 3 m high at (5, 5).
pub fn yard() -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    for y in 0..21 {
        for x in 0..21 {
            points.push(at(f64::from(x), f64::from(y), 0.0));
        }
    }
    for k in 1..=30 {
        points.push(at(5.0, 5.0, f64::from(k) * 0.1));
    }
    points
}

/// A session looking at `points`, every part of them loaded.
pub fn open_points(points: Vec<[f64; 3]>) -> Session {
    let mut src = MemSource::new(points);
    let built = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.seed(0x1234_5678, 0x9abc_def0);
    let scene = s.scene_open("yard", built.tree.clone());
    s.min_px = 0.0;
    s.resize(W, H);
    for _ in 0..100 {
        s.update(W / H, H);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    // Drawn in plan, as surveyors draw: from straight above.
    s.run("view.top", &Value::Null).unwrap();
    s.update(W / H, H);
    s
}

pub fn open() -> Session {
    open_points(yard())
}

/// Where a place in the world is on the screen, in the main view.
pub fn on_screen(s: &Session, world: [f64; 3]) -> (f32, f32) {
    let o = s.origin();
    let local = Vec3::new((world[0] - o[0]) as f32, (world[1] - o[1]) as f32, (world[2] - o[2]) as f32);
    let (u, v) = s.camera.project(local, W / H).expect("in front of the camera");
    (u * W, v * H)
}

pub fn pointer(s: &mut Session, kind: PointerKind, (x, y): (f32, f32), mods: u8) {
    s.pointer(PointerEvent { kind, x, y, button: Button::Left, mods });
}

/// A click at a place on the screen. Time passes after it, so two clicks
/// are never taken for a double click unless a test means one.
pub fn click_xy(s: &mut Session, at: (f32, f32), mods: u8) {
    pointer(s, PointerKind::Down, at, mods);
    pointer(s, PointerKind::Up, at, mods);
    s.advance(500.0);
}

pub fn click(s: &mut Session, world: [f64; 3]) {
    let xy = on_screen(s, world);
    click_xy(s, xy, 0);
}

pub fn shift_click(s: &mut Session, world: [f64; 3]) {
    let xy = on_screen(s, world);
    click_xy(s, xy, SHIFT);
}

/// Two clicks in one place with no time between them.
pub fn double_click(s: &mut Session, world: [f64; 3]) {
    let xy = on_screen(s, world);
    for _ in 0..2 {
        pointer(s, PointerKind::Down, xy, 0);
        pointer(s, PointerKind::Up, xy, 0);
    }
    s.advance(500.0);
}

/// Press at one place, move in steps to another, let go there.
pub fn drag(s: &mut Session, from: (f32, f32), to: (f32, f32)) {
    pointer(s, PointerKind::Down, from, 0);
    for k in 1..=4 {
        let t = k as f32 / 4.0;
        pointer(s, PointerKind::Move, (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t), 0);
    }
    pointer(s, PointerKind::Up, to, 0);
    s.advance(500.0);
}

/// A key as the page sends it: a letter by its key and code, others by name.
pub fn key(s: &mut Session, key: &str) -> bool {
    key_with(s, key, 0)
}

pub fn key_with(s: &mut Session, key: &str, mods: u8) -> bool {
    let code = match key.chars().next() {
        Some(c) if key.len() == 1 && c.is_ascii_alphabetic() => format!("Key{}", c.to_ascii_uppercase()),
        _ => key.to_string(),
    };
    s.key(key, &code, mods, false)
}

pub fn ctrl(s: &mut Session, letter: &str) -> bool {
    key_with(s, letter, CTRL)
}

pub fn draw(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("draw")).unwrap()
}

pub fn objects(s: &Session) -> Vec<Value> {
    draw(s)["objects"].as_array().cloned().unwrap_or_default()
}

pub fn steps(s: &Session) -> Vec<String> {
    draw(s)["steps"].as_array().map(|a| a.iter().map(|st| st["name"].as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

pub fn message(s: &Session) -> String {
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    status["message"].as_str().unwrap_or("").to_string()
}

/// A corner of an object as numbers.
pub fn corner(object: &Value, i: usize) -> [f64; 3] {
    let p = &object["points"][i];
    [p[0].as_f64().unwrap(), p[1].as_f64().unwrap(), p[2].as_f64().unwrap()]
}

pub fn near(a: [f64; 3], b: [f64; 3], within: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= within)
}

/// Draw a line through places with the line tool, finishing with Enter.
pub fn draw_line(s: &mut Session, places: &[[f64; 3]]) {
    key(s, "l");
    for p in places {
        click(s, *p);
    }
    key(s, "Enter");
}

/// A panel as data.
pub fn panel(s: &Session, id: &str) -> Value {
    let all = serde_json::to_value(s.panels()).unwrap();
    all.as_array().unwrap().iter().find(|p| p["id"] == id).cloned().expect("the panel exists")
}

/// The first widget in a panel whose label, text or title is `label`,
/// looking inside groups, rows and cards.
pub fn widget(panel: &Value, label: &str) -> Option<Value> {
    fn walk(items: &Value, label: &str) -> Option<Value> {
        for w in items.as_array()? {
            if w["label"] == label || w["text"] == label || w["title"] == label {
                // A row shows the label of the field inside it: the field is what is wanted.
                if w["w"] == "row" {
                    if let Some(inner) = w["items"].as_array().and_then(|items| items.iter().find(|i| i["label"] == label)) {
                        return Some(inner.clone());
                    }
                }
                return Some(w.clone());
            }
            if let Some(found) = walk(&w["items"], label) {
                return Some(found);
            }
        }
        None
    }
    walk(&panel["widgets"], label)
}

/// The labels of the buttons in a panel's group.
pub fn group_buttons(panel: &Value, group: &str) -> Vec<String> {
    widget(panel, group).and_then(|g| g["items"].as_array().cloned()).unwrap_or_default().iter().filter_map(|w| w["label"].as_str().map(str::to_string)).collect()
}

/// Run what a widget runs, with `value` as its argument when it takes one.
pub fn press(s: &mut Session, w: &Value, value: Option<Value>) -> Result<Value, String> {
    let run = &w["run"];
    let mut args = if run["args"].is_object() { run["args"].clone() } else { json!({}) };
    if let (Some(arg), Some(v)) = (run["arg"].as_str(), value) {
        args[arg] = v;
    }
    s.run(run["id"].as_str().unwrap(), &args)
}

/// A drag from one place in the world to another, as seen in the main view.
pub fn drag_world(s: &mut Session, from: [f64; 3], to: [f64; 3]) {
    let (a, b) = (on_screen(s, from), on_screen(s, to));
    drag(s, a, b);
}
