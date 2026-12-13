use datum_core::layout::{Dir, Dock, Node, Side, PANELS};
use datum_core::session::Session;
use datum_core::settings::Settings;
use serde_json::{json, Value};

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

fn views(node: &Node) -> usize {
    match node {
        Node::View => 1,
        Node::Tabs { .. } => 0,
        Node::Split { a, b, .. } => views(a) + views(b),
    }
}

fn ratios(node: &Node, out: &mut Vec<f32>) {
    if let Node::Split { ratio, a, b, .. } = node {
        out.push(*ratio);
        ratios(a, out);
        ratios(b, out);
    }
}

fn empty_tabs(node: &Node) -> bool {
    match node {
        Node::View => false,
        Node::Tabs { panels, .. } => panels.is_empty(),
        Node::Split { a, b, .. } => empty_tabs(a) || empty_tabs(b),
    }
}

#[test]
fn the_default_layout_holds_every_panel_once_around_one_view() {
    let dock = Dock::default();
    assert_eq!(sorted(dock.panels()), sorted(PANELS.iter().map(|p| p.to_string()).collect()));
    assert_eq!(views(&dock.root), 1);
}

#[test]
fn moving_a_panel_keeps_every_panel_exactly_once() {
    let mut dock = Dock::default();
    let all = sorted(dock.panels());
    let sides = [Side::Left, Side::Right, Side::Top, Side::Bottom, Side::Tab];
    let mut seed = 7u32;
    for step in 0..200 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let panel = PANELS[(seed >> 8) as usize % PANELS.len()];
        let target = if step % 5 == 0 { "view" } else { PANELS[(seed >> 16) as usize % PANELS.len()] };
        let _ = dock.move_panel(panel, target, sides[(seed >> 24) as usize % sides.len()]);
        assert_eq!(sorted(dock.panels()), all, "after step {step}");
        assert_eq!(views(&dock.root), 1, "after step {step}");
        assert!(!empty_tabs(&dock.root), "no empty stacks are left behind after step {step}");
    }
}

#[test]
fn closing_last_tab_collapses_the_split() {
    let mut dock = Dock { root: Node::Split { dir: Dir::Row, ratio: 0.3, a: Box::new(Node::Tabs { panels: vec!["look".into()], active: 0 }), b: Box::new(Node::View) } };
    dock.close("look");
    assert_eq!(dock.root, Node::View);
    dock.open("look");
    assert_eq!(dock.panels(), ["look"]);
    assert_eq!(views(&dock.root), 1);
    dock.open("look");
    assert_eq!(dock.panels(), ["look"], "opening an open panel does not add it twice");
}

#[test]
fn panels_dock_beside_a_target_or_stack_as_tabs() {
    let mut dock = Dock { root: Node::View };
    dock.open("look");
    dock.move_panel("look", "view", Side::Left).unwrap();
    assert!(matches!(&dock.root, Node::Split { dir: Dir::Row, a, .. } if matches!(**a, Node::Tabs { .. })), "{:?}", dock.root);
    dock.open("clip");
    dock.move_panel("clip", "look", Side::Tab).unwrap();
    assert!(matches!(&dock.root, Node::Split { a, .. } if matches!(&**a, Node::Tabs { panels, active } if panels == &["look", "clip"] && *active == 1)));
    dock.activate("look");
    assert!(matches!(&dock.root, Node::Split { a, .. } if matches!(&**a, Node::Tabs { active: 0, .. })));
    dock.move_panel("clip", "look", Side::Bottom).unwrap();
    assert!(matches!(&dock.root, Node::Split { a, .. } if matches!(&**a, Node::Split { dir: Dir::Column, .. })));

    assert!(dock.move_panel("nope", "view", Side::Left).is_err());
    assert!(dock.move_panel("look", "nowhere", Side::Left).is_err());
    assert!(dock.move_panel("look", "view", Side::Tab).is_err(), "the view is not a stack of tabs");
    let before = dock.clone();
    dock.move_panel("look", "look", Side::Tab).unwrap();
    assert_eq!(dock, before, "a panel dropped on itself stays put");
}

#[test]
fn ratios_stay_between_0_1_and_0_9() {
    let mut dock = Dock::default();
    for ratio in [-3.0, 0.0, 0.5, 0.97, 44.0, f32::NAN] {
        dock.resize(&[], ratio).unwrap();
        let mut all = Vec::new();
        ratios(&dock.root, &mut all);
        assert!(all.iter().all(|r| (0.1..=0.9).contains(r)), "{all:?}");
    }
    assert!(dock.resize(&[0, 0, 0, 0, 0, 0, 0, 0], 0.5).is_err(), "there is no split that deep");
}

#[test]
fn saved_layout_round_trips() {
    let mut dock = Dock::default();
    dock.move_panel("clip", "view", Side::Bottom).unwrap();
    let text = serde_json::to_string(&dock).unwrap();
    assert_eq!(serde_json::from_str::<Dock>(&text).unwrap(), dock);

    // What comes back from storage is checked before it is trusted.
    let none = Dock { root: Node::Tabs { panels: vec!["look".into()], active: 0 } };
    assert_eq!(none.sanitized(), Dock::default(), "a layout with no view is no layout");
    let two = Dock { root: Node::Split { dir: Dir::Row, ratio: 0.5, a: Box::new(Node::View), b: Box::new(Node::View) } };
    assert_eq!(two.sanitized(), Dock::default());
    let odd = Dock { root: Node::Split { dir: Dir::Row, ratio: 7.0, a: Box::new(Node::Tabs { panels: vec!["look".into(), "mystery".into(), "look".into()], active: 9 }), b: Box::new(Node::View) } }.sanitized();
    assert_eq!(odd.panels(), ["look"], "unknown and repeated panels are dropped");
    let mut all = Vec::new();
    ratios(&odd.root, &mut all);
    assert_eq!(all, [0.9]);
}

#[test]
fn layout_commands_move_save_load_and_reset() {
    let mut s = Session::new();
    let layout = |s: &Session| -> Value { serde_json::from_str(&s.snapshot("layout")).unwrap() };
    let start = layout(&s);
    assert_eq!(start["saved"], json!([]));
    let rev = s.revision("layout");

    s.run("layout.move", &json!({ "panel": "clip", "target": "view", "side": "bottom" })).unwrap();
    assert_ne!(s.revision("layout"), rev);
    assert_ne!(layout(&s)["dock"], start["dock"]);
    assert!(s.run("layout.move", &json!({ "panel": "clip", "target": "view", "side": "diagonal" })).is_err());

    s.run("layout.save", &json!({ "name": " Survey " })).unwrap();
    assert_eq!(layout(&s)["saved"], json!(["Survey"]));
    assert!(s.run("layout.save", &json!({ "name": "" })).is_err());
    s.run("layout.reset", &Value::Null).unwrap();
    assert_eq!(layout(&s)["dock"], start["dock"]);
    s.run("layout.load", &json!({ "name": "Survey" })).unwrap();
    assert_ne!(layout(&s)["dock"], start["dock"]);
    assert!(s.run("layout.load", &json!({ "name": "missing" })).is_err());

    s.run("layout.close", &json!({ "panel": "look" })).unwrap();
    assert!(!layout(&s)["open"].as_array().unwrap().contains(&json!("look")));
    s.run("layout.open", &json!({ "panel": "look" })).unwrap();
    assert!(layout(&s)["open"].as_array().unwrap().contains(&json!("look")));
    assert!(s.run("layout.open", &json!({ "panel": "mystery" })).is_err());

    // Layouts are kept with the settings.
    let mut fresh = Session::new();
    fresh.apply_settings(Settings::from_json(&s.settings().to_json()));
    assert_eq!(layout(&fresh)["saved"], json!(["Survey"]));
    assert_eq!(layout(&fresh)["dock"], layout(&s)["dock"]);
    s.run("layout.delete", &json!({ "name": "Survey" })).unwrap();
    assert_eq!(layout(&s)["saved"], json!([]));
}
