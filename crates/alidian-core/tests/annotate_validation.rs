//! Validation: what breaks the label list's rules, each finding naming its object.

mod draw_common;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

fn findings(s: &Session) -> Vec<(String, String, String)> {
    let v: Value = serde_json::from_str(&s.snapshot("validation")).unwrap();
    v["findings"].as_array().unwrap().iter().map(|f| (f["rule"].as_str().unwrap().to_string(), f["object"].as_str().unwrap().to_string(), f["message"].as_str().unwrap().to_string())).collect()
}

fn of_rule(s: &Session, rule: &str) -> Vec<String> {
    findings(s).into_iter().filter(|f| f.0 == rule).map(|f| f.2).collect()
}

/// A session holding these objects, as a project file would bring them.
fn with(objects: Value) -> Session {
    let mut s = open();
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": objects }).to_string(), false).unwrap();
    s
}

fn line(id: &str, name: &str, label: Option<&str>, points: Value) -> Value {
    json!({ "id": id, "name": name, "label": label, "shape": { "kind": "polyline", "points": points } })
}

#[test]
fn missing_required_attributes_are_found() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    key(&mut s, "b");
    for p in [at(2.0, 4.0, 0.0), at(6.0, 4.0, 0.0), at(6.0, 6.0, 0.0)] {
        click(&mut s, p);
    }
    assert!(of_rule(&s, "missing_attribute").is_empty());
    s.run("attr.set", &json!({ "key": "occluded", "value": null })).unwrap();
    assert_eq!(of_rule(&s, "missing_attribute"), ["Car 1: Occluded is required."]);
}

#[test]
fn link_counts_and_targets_are_checked() {
    let mut s = with(json!([
        line("l", "Lane line 1", Some("lane_line"), json!([[0.0, 0.0, 0.0], [9.0, 0.0, 0.0]])),
        line("e", "Stop line 1", Some("stop_line"), json!([[0.0, 4.0, 0.0], [9.0, 4.0, 0.0]])),
        { "id": "lane", "name": "Lane 1", "label": "lane", "shape": { "kind": "polygon", "points": [[0.0, 0.5, 0.0], [9.0, 0.5, 0.0], [9.0, 3.5, 0.0]] }, "links": [{ "kind": "boundary", "to": "l" }, { "kind": "boundary", "to": "e" }, { "kind": "boundary", "to": "gone" }] }
    ]));
    let targets = of_rule(&s, "link_target");
    assert!(targets.iter().any(|m| m.contains("Stop line 1")), "{targets:?}");
    assert!(targets.iter().any(|m| m.contains("gone")), "{targets:?}");
    assert!(of_rule(&s, "link_count").iter().any(|m| m.contains("at most 2")));
    s.run("draw.select", &json!({ "id": "lane" })).unwrap();
    s.run("link.remove", &json!({ "kind": "boundary", "to": "e" })).unwrap();
    s.run("link.remove", &json!({ "kind": "boundary", "to": "gone" })).unwrap();
    assert_eq!(of_rule(&s, "link_count"), ["Lane 1: needs at least 2 boundary links; it has 1."]);
}

#[test]
fn a_z_spike_is_found_and_a_steady_slope_is_not() {
    let s = with(json!([
        line("a", "Kerb 1", None, json!([[0.0, 0.0, 100.0], [2.0, 0.0, 100.0], [4.0, 0.0, 103.0], [6.0, 0.0, 100.0], [8.0, 0.0, 100.0]])),
        line("b", "Ramp 1", None, json!([[0.0, 5.0, 100.0], [2.0, 5.0, 101.0], [4.0, 5.0, 102.0], [6.0, 5.0, 103.0]]))
    ]));
    assert_eq!(of_rule(&s, "z_spike"), ["Kerb 1: corner 3 stands 3.00 m off the line of its neighbours."]);
}

#[test]
fn self_crossing_polygons_are_found() {
    let s = with(json!([{ "id": "p", "name": "Plot 1", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]] } }]));
    assert_eq!(of_rule(&s, "self_crossing"), ["Plot 1: its outline crosses itself."]);
}

#[test]
fn duplicate_vertices_within_the_tolerance_are_found() {
    let s = with(json!([
        line("a", "Edge 1", None, json!([[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.003, 0.0, 0.0], [9.0, 0.0, 0.0]])),
        line("b", "Edge 2", None, json!([[0.0, 3.0, 0.0], [5.0, 3.0, 0.0], [5.010, 3.0, 0.0], [9.0, 3.0, 0.0]]))
    ]));
    assert_eq!(of_rule(&s, "duplicate_vertex"), ["Edge 1: corners 2 and 3 are 3 mm apart."]);
}

#[test]
fn a_box_outside_its_class_size_is_found() {
    let s = with(json!([{ "id": "c", "name": "Car 1", "label": "car", "attrs": { "occluded": "None" }, "shape": { "kind": "cuboid", "center": [0.0, 0.0, 1.0], "size": [9.0, 1.8, 1.5], "yaw": 0.0 } }]));
    assert_eq!(of_rule(&s, "box_size"), ["Car 1: 9.00 m long, outside Car's 3.00 to 6.00 m."]);
}

#[test]
fn a_track_with_missing_frames_is_found() {
    let pose = |x: f64| json!({ "center": [x, 0.0, 1.0], "size": [4.0, 1.8, 1.5], "yaw": 0.0 });
    let s = with(json!([
        { "id": "a", "name": "Car 1", "shape": { "kind": "cuboid", "center": [0.0, 0.0, 1.0], "size": [4.0, 1.8, 1.5], "yaw": 0.0 }, "track": { "keys": { "0": pose(0.0), "30": pose(30.0) } } },
        { "id": "b", "name": "Car 2", "shape": { "kind": "cuboid", "center": [0.0, 5.0, 1.0], "size": [4.0, 1.8, 1.5], "yaw": 0.0 }, "track": { "keys": { "0": pose(0.0), "5": pose(5.0), "10": pose(10.0) } } }
    ]));
    assert_eq!(of_rule(&s, "track_gap"), ["Car 1: no key frame from frame 0 to frame 30; the box between is guessed."]);
}

#[test]
fn turning_a_rule_off_hides_its_findings() {
    let mut s = with(json!([{ "id": "p", "name": "Plot 1", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]] } }]));
    assert_eq!(of_rule(&s, "self_crossing").len(), 1);
    let off = widget(&panel(&s, "validation"), "Crossing outlines").expect("a switch for the rule");
    press(&mut s, &off, None).unwrap();
    assert!(of_rule(&s, "self_crossing").is_empty());
    assert_eq!(panel(&s, "validation")["title"], "Validation (0)");
}

#[test]
fn a_finding_takes_you_to_its_object_and_frame() {
    let mut s = with(json!([
        line("a", "Kerb 1", None, json!([[512_010.0, 4_649_010.0, 100.0], [512_012.0, 4_649_010.0, 100.0], [512_014.0, 4_649_010.0, 103.0], [512_016.0, 4_649_010.0, 100.0]]))
    ]));
    assert_eq!(panel(&s, "validation")["title"], "Validation (1)");
    let go = widget(&panel(&s, "validation"), "Kerb 1: corner 3 stands 3.00 m off the line of its neighbours.").expect("a finding to click");
    press(&mut s, &go, None).unwrap();
    assert_eq!(draw(&s)["selected"][0], "a");
    let o = s.origin();
    let target = s.camera.target;
    assert!(((f64::from(target.x) + o[0]) - 512_013.0).abs() < 0.5 && ((f64::from(target.y) + o[1]) - 4_649_010.0).abs() < 0.5, "{target}");
}

/// How many findings the Validation panel lists under a rule's title, and
/// its button for more of them.
fn listed(s: &Session, title: &str) -> (usize, Option<Value>) {
    let group = widget(&panel(s, "validation"), title).unwrap_or_else(|| panic!("a group called {title}"));
    let items = group["items"].as_array().unwrap();
    (items.iter().filter(|w| w["run"]["id"] == "validation.go").count(), items.iter().find(|w| w["run"]["id"] == "validation.more").cloned())
}

#[test]
fn findings_past_a_hundred_are_reached_with_show_more() {
    // 250 car boxes 20 m long: each breaks the box size rule once.
    let cars: Vec<Value> = (0..250).map(|i| json!({ "id": format!("car-{i:03}"), "name": format!("Car {}", i + 1), "label": "car", "attrs": { "occluded": "None" }, "shape": { "kind": "cuboid", "center": at(10.0, 10.0, 1.0), "size": [20.0, 1.8, 1.5], "yaw": 0.0 } })).collect();
    let mut s = with(json!(cars));
    assert_eq!(of_rule(&s, "box_size").len(), 250);
    let (shown, more) = listed(&s, "Box sizes (250)");
    assert_eq!(shown, 100);
    let more = more.expect("a button for the rest");
    assert_eq!(more["label"], "Show 100 more");
    press(&mut s, &more, None).unwrap();
    let (shown, more) = listed(&s, "Box sizes (250)");
    assert_eq!(shown, 200);
    let more = more.expect("a button for the last fifty");
    assert_eq!(more["label"], "Show 50 more");
    press(&mut s, &more, None).unwrap();
    // Asked for again and again, the list never passes what there is.
    for _ in 0..3 {
        s.run("validation.more", &json!({ "rule": "box_size" })).unwrap();
    }
    let (shown, more) = listed(&s, "Box sizes (250)");
    assert_eq!(shown, 250);
    assert!(more.is_none(), "nothing is left to show");
}

#[test]
fn more_findings_are_asked_for_by_rule() {
    let mut s = open();
    assert_eq!(s.run("validation.more", &json!({})).unwrap_err(), "This needs a \"rule\".");
    assert_eq!(s.run("validation.more", &json!({ "rule": "no_such_rule" })).unwrap_err(), "This needs a \"rule\".");
    assert!(s.run("validation.more", &json!({ "rule": "box_size" })).is_ok());
}
