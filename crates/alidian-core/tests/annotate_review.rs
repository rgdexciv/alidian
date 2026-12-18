//! What the Annotation review found: tracked boxes shown, checked and moved
//! where they are; painting that reaches every loaded part and says what it
//! did; opening a project undone whole; proposals tied to their frame;
//! painted labels counted as in use; and a project file that cannot ask for
//! more memory than there is.

mod draw_common;
use alidian_core::io::MemSource;
use alidian_core::keymap::ALT;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use draw_common::{at, drag_world, key, key_with, message, objects, open, open_points, panel, press, steps, widget, H, W};
use serde_json::{json, Value};

/// Flat ground, and a 4 x 2 x 1.5 m car's shell with its middle at (`car_x`, 0).
fn frame_points(car_x: Option<f64>) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for i in -40..40 {
        for j in -20..20 {
            out.push([f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0]);
        }
    }
    if let Some(x) = car_x {
        for a in 0..=20 {
            for b in 0..=10 {
                for h in 1..=7 {
                    if a == 0 || a == 20 || b == 0 || b == 10 || h == 7 {
                        out.push([x + f64::from(a) * 0.2 - 2.0, f64::from(b) * 0.2 - 1.0, f64::from(h) * 0.2]);
                    }
                }
            }
        }
    }
    out
}

fn frames() -> Vec<Built> {
    (0..3).map(|f| octree::build(&mut MemSource::new(frame_points(Some(4.0 + f as f64))), &BuildOpts::default(), &mut |_| {}).unwrap()).collect()
}

fn serve(s: &mut Session, frames: &[Built]) {
    for _ in 0..40 {
        s.update(W / H, H);
        let wanted = s.frames_wanted();
        for &i in &wanted {
            s.frame_ready(i as usize, frames[i as usize].tree.clone());
        }
        let nodes = s.node_wanted();
        for &(scene, node) in &nodes {
            let f = (0..frames.len()).find(|f| s.frame_scene(*f) == Some(scene)).unwrap_or(0);
            s.node_load(scene, node, frames[f].chunks[node as usize].clone());
        }
        s.advance(16.0);
        if wanted.is_empty() && nodes.is_empty() && !s.following() {
            break;
        }
    }
}

/// Three frames with positions (the sensor still), a car driving 1 m a frame from x = 4.
fn drive() -> (Session, Vec<Built>) {
    let frames = frames();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s.recording_open("drive", "KITTI raw", vec![0.0, 0.1, 0.2], vec![[0.0; 3]; 3], true);
    serve(&mut s, &frames);
    s.run("view.fit", &Value::Null).unwrap();
    s.update(W / H, H);
    (s, frames)
}

fn place_car(s: &mut Session, length: f64) {
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    s.run("draw.cuboid", &Value::Null).unwrap();
    s.place_box([4.0, 0.0, 0.75], [length, 2.0, 1.5], 0.0).unwrap();
}

fn car(s: &Session) -> Value {
    objects(s)[0].clone()
}

fn findings(s: &Session) -> Vec<String> {
    let v: Value = serde_json::from_str(&s.snapshot("validation")).unwrap();
    v["findings"].as_array().unwrap().iter().map(|f| f["message"].as_str().unwrap().to_string()).collect()
}

fn number(p: &Value, label: &str) -> f64 {
    widget(p, label).unwrap_or_else(|| panic!("no field {label}"))["value"].as_f64().unwrap()
}

#[test]
fn a_tracked_box_shows_validates_and_frames_where_it_is() {
    let (mut s, frames) = drive();
    place_car(&mut s, 10.0);
    assert!(findings(&s).iter().any(|f| f.contains("10.00 m long")), "{:?}", findings(&s));
    let id = car(&s)["id"].clone();
    s.run("draw.update", &json!({ "id": id, "size_x": 4.5 })).unwrap();
    s.run("draw.update", &json!({ "id": id, "yaw": 30.0 })).unwrap();
    let p = panel(&s, "draw");
    assert_eq!(number(&p, "Length (m)"), 4.5);
    assert!((number(&p, "Heading (degrees)") - 30.0).abs() < 1e-6);
    assert!(!findings(&s).iter().any(|f| f.contains("long")), "{:?}", findings(&s));

    // A key far along on the last frame: going to the box frames it there.
    s.run("frame.goto", &json!({ "frame": 3 })).unwrap();
    serve(&mut s, &frames);
    s.run("track.key", &Value::Null).ok();
    s.run("draw.select", &json!({ "id": id })).unwrap();
    s.run("draw.update", &json!({ "id": id, "cx": 300.0 })).unwrap();
    s.run("view.top", &Value::Null).unwrap();
    s.run("validation.go", &json!({ "object": id })).unwrap();
    let x = f64::from(s.camera.target.x) + s.origin()[0];
    assert!((x - 300.0).abs() < 1.0, "the view went to x = {x}");
}

#[test]
fn a_box_is_moved_by_its_middle_fields() {
    let mut s = open();
    s.run("draw.cuboid", &Value::Null).unwrap();
    s.place_box(at(5.0, 5.0, 0.75), [4.0, 2.0, 1.5], 0.0).unwrap();
    let p = panel(&s, "draw");
    for label in ["Middle X (m)", "Middle Y (m)", "Middle Z (m)"] {
        assert!(widget(&p, label).is_some(), "no field {label}");
    }
    press(&mut s, &widget(&p, "Middle X (m)").unwrap(), Some(json!(at(9.5, 0.0, 0.0)[0]))).unwrap();
    assert_eq!(car(&s)["now"]["center"][0], at(9.5, 0.0, 0.0)[0]);

    // On a key frame of a tracked box, the field moves that key.
    let (mut s, _) = drive();
    place_car(&mut s, 4.0);
    let p = panel(&s, "draw");
    press(&mut s, &widget(&p, "Middle X (m)").unwrap(), Some(json!(4.6))).unwrap();
    assert_eq!(car(&s)["track"]["keys"]["0"]["center"][0], 4.6);
}

/// A grid of points 5 cm apart, `n` a side, from the yard's corner.
fn grid(n: u32) -> Vec<[f64; 3]> {
    (0..n).flat_map(|y| (0..n).map(move |x| at(f64::from(x) * 0.05, f64::from(y) * 0.05, 0.0))).collect()
}

fn painted(s: &Session, total: u32) -> usize {
    let scene = s.scenes().next().unwrap().0;
    (0..total).filter(|i| s.painted_class(scene, *i).is_some()).count()
}

/// A rectangle stroke from one corner of the view to the other.
fn paint_everything(s: &mut Session) {
    key_with(s, "k", ALT);
    draw_common::drag(s, (1.0, 1.0), (W - 1.0, H - 1.0));
}

#[test]
fn painting_reaches_every_loaded_part_and_says_what_it_did() {
    let mut s = open_points(grid(400));
    // Every part is loaded; now fewer are drawn.
    s.budget = 20_000;
    s.update(W / H, H);
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    paint_everything(&mut s);
    let count = painted(&s, 400 * 400);
    assert!(count > 150_000, "{count} painted: the loaded points under the stroke, drawn or not");
    assert!(message(&s).contains("Painted"), "{}", message(&s));
}

#[test]
fn painting_says_what_it_left_where_parts_are_not_loaded() {
    let built = octree::build(&mut MemSource::new(grid(400)), &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.budget = 20_000;
    let scene = s.scene_open("grid", built.tree.clone());
    s.resize(W, H);
    for _ in 0..50 {
        s.update(W / H, H);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    s.run("view.top", &Value::Null).unwrap();
    s.update(W / H, H);
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    paint_everything(&mut s);
    let said = message(&s);
    assert!(said.contains("not loaded"), "{said}");
}

#[test]
fn opening_a_project_is_undone_whole() {
    let mut a = open();
    a.run("label.class_set", &json!({ "id": "car", "field": "name", "value": "Auto" })).unwrap();
    a.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut a, "k", ALT);
    drag_world(&mut a, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    let point = 3 * 21 + 3;
    assert_eq!(a.painted_class(0, point).as_deref(), Some("ground"));

    let mut b = open();
    b.run("draw.cuboid", &Value::Null).unwrap();
    b.place_box(at(15.0, 15.0, 0.75), [4.0, 2.0, 1.5], 0.0).unwrap();
    a.project_load(&b.project_json(), true).unwrap();
    assert_eq!(a.painted_class(0, point), None);
    assert_eq!(steps(&a), ["Open project"]);

    a.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(a.painted_class(0, point).as_deref(), Some("ground"), "the paint came back with the project");
    assert_eq!(a.label_list().taxonomy.find("car").unwrap().name, "Auto");
    assert!(objects(&a).is_empty());
    // What is undone or redone next is the project's own.
    assert!(a.run("edit.redo", &Value::Null).is_err() || a.painted_class(0, point).as_deref() == Some("ground"));
    assert_eq!(a.painted_class(0, point).as_deref(), Some("ground"));
}

#[test]
fn proposals_are_dropped_when_the_frame_changes() {
    let (mut s, frames) = drive();
    s.run("prelabel.run", &Value::Null).unwrap();
    let count = |s: &Session| serde_json::from_str::<Value>(&s.snapshot("labels")).unwrap()["proposals"].as_array().map_or(0, Vec::len);
    assert!(count(&s) > 0, "{}", message(&s));
    s.run("frame.goto", &json!({ "frame": 2 })).unwrap();
    serve(&mut s, &frames);
    assert_eq!(count(&s), 0);
}

#[test]
fn a_painted_label_is_in_use() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut s, "k", ALT);
    drag_world(&mut s, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    let no = s.run("label.class_delete", &json!({ "id": "ground" })).unwrap_err();
    assert!(no.contains("painted"), "{no}");
    let no = s.run("label.class_set", &json!({ "id": "ground", "field": "geometry", "value": "box" })).unwrap_err();
    assert!(no.contains("painted"), "{no}");
    let mut list: Value = serde_json::from_str(&s.label_list().taxonomy.to_json()).unwrap();
    list["classes"].as_array_mut().unwrap().retain(|c| c["id"] != "ground");
    let no = s.labels_load(&list.to_string()).unwrap_err();
    assert!(no.contains("ground") || no.contains("Ground"), "{no}");
}

/// Whether the dock shows `panel` at the front of its tabs.
fn in_front(layout: &Value, panel: &str) -> bool {
    if let (Some(panels), Some(active)) = (layout.get("panels").and_then(Value::as_array), layout.get("active").and_then(Value::as_u64)) {
        if panels.get(active as usize).is_some_and(|p| p == panel) {
            return true;
        }
    }
    match layout {
        Value::Object(m) => m.values().any(|v| in_front(v, panel)),
        Value::Array(a) => a.iter().any(|v| in_front(v, panel)),
        _ => false,
    }
}

#[test]
fn painting_says_what_it_did() {
    let mut s = open();
    key(&mut s, "k");
    let layout: Value = serde_json::from_str(&s.snapshot("layout")).unwrap();
    assert!(in_front(&layout, "labels"), "the brush's options come forward");
    key_with(&mut s, "k", ALT);
    drag_world(&mut s, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    assert!(message(&s).contains("Pick a label"), "{}", message(&s));
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    drag_world(&mut s, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    let said = message(&s);
    assert!(said.contains("Painted") && said.contains("Ground"), "{said}");
    let look: Value = serde_json::from_str(&s.snapshot("look")).unwrap();
    assert_eq!(look["mode"], "label", "the painted labels are shown");
}

#[test]
fn a_project_asking_for_too_many_points_is_refused_not_fatal() {
    let huge = 1_000_000_001u64;
    {
        // Nothing painted in it: nothing is kept, nothing is held.
        let mut s = open();
        let none = json!({ "alidian": "project", "version": 1, "painted": { "codes": [], "scans": { "x": { "total": huge, "runs": [[huge, 0]] } } } });
        s.project_load(&none.to_string(), false).unwrap();
        assert!(s.painted_class(0, 0).is_none());
    }
    let mut s = open();
    let big = json!({ "alidian": "project", "version": 1, "painted": { "codes": ["ground"], "scans": { "x": { "total": huge, "runs": [[huge, 1]] } } } });
    let no = s.project_load(&big.to_string(), false).unwrap_err();
    assert!(no.contains("points"), "{no}");
}
