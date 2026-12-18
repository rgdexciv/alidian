//! Typed links between labelled objects: a lane and its boundaries.

mod draw_common;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

/// A lane line along y = 4, a road edge along y = 10, and a lane between
/// them (selected, the polygon tool in hand). Returns their ids.
fn street() -> (Session, [String; 3]) {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "lane_line" })).unwrap();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(16.0, 4.0, 0.0)]);
    s.run("label.pick", &json!({ "id": "road_edge" })).unwrap();
    draw_line(&mut s, &[at(2.0, 10.0, 0.0), at(16.0, 10.0, 0.0)]);
    s.run("label.pick", &json!({ "id": "lane" })).unwrap();
    key(&mut s, "o");
    for p in [at(3.0, 5.0, 0.0), at(15.0, 5.0, 0.0), at(15.0, 9.0, 0.0), at(3.0, 9.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    let ids = [0, 1, 2].map(|i| objects(&s)[i]["id"].as_str().unwrap().to_string());
    (s, ids)
}

fn links(s: &Session, i: usize) -> Vec<(String, String)> {
    objects(s)[i]["links"].as_array().cloned().unwrap_or_default().iter().map(|l| (l["kind"].as_str().unwrap().to_string(), l["to"].as_str().unwrap().to_string())).collect()
}

#[test]
fn a_lane_links_to_its_boundaries() {
    let (mut s, [line, edge, lane]) = street();
    assert_eq!(draw(&s)["selected"][0], lane.as_str());
    s.run("link.start", &json!({ "kind": "boundary" })).unwrap();
    click(&mut s, at(6.0, 4.0, 0.0));
    s.run("link.start", &json!({ "kind": "boundary" })).unwrap();
    click(&mut s, at(6.0, 10.0, 0.0));
    assert_eq!(links(&s, 2), [("boundary".to_string(), line.clone()), ("boundary".to_string(), edge.clone())]);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Link boundary"));
    // The rule allows two: a third is refused.
    assert!(s.run("link.add", &json!({ "kind": "boundary", "to": line })).is_err());
    // Shown with the form, each with a way to it.
    let form = panel(&s, "attributes");
    assert!(widget(&form, "Boundary (2 of 2)").is_some());
    let remove = widget(&form, &format!("Remove the boundary link to {}", objects(&s)[0]["name"].as_str().unwrap())).expect("a remove button");
    press(&mut s, &remove, None).unwrap();
    assert_eq!(links(&s, 2), [("boundary".to_string(), edge)]);
}

#[test]
fn a_link_to_a_class_the_rule_does_not_allow_is_refused() {
    let (mut s, [_, _, lane]) = street();
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    key(&mut s, "b");
    for p in [at(4.0, 14.0, 0.0), at(8.0, 14.0, 0.0), at(8.0, 16.0, 0.0)] {
        click(&mut s, p);
    }
    let car = objects(&s)[3]["id"].as_str().unwrap().to_string();
    s.run("draw.select", &json!({ "id": lane })).unwrap();
    let wrong = s.run("link.add", &json!({ "kind": "boundary", "to": car })).unwrap_err();
    assert!(wrong.contains("Car"), "{wrong}");
    let kind = s.run("link.add", &json!({ "kind": "parent", "to": car })).unwrap_err();
    assert!(kind.contains("parent"), "{kind}");
    assert!(s.run("link.add", &json!({ "kind": "boundary", "to": lane })).is_err(), "not to itself");
    assert!(links(&s, 2).is_empty());
}

#[test]
fn deleting_an_object_removes_links_to_it_and_undo_brings_both_back() {
    let (mut s, [line, _, lane]) = street();
    s.run("link.add", &json!({ "kind": "boundary", "to": line })).unwrap();
    s.run("draw.select", &json!({ "id": line })).unwrap();
    key(&mut s, "Delete");
    assert_eq!(objects(&s).len(), 2);
    assert!(objects(&s).iter().all(|o| o["links"].as_array().is_none_or(|l| l.is_empty())));
    ctrl(&mut s, "z");
    let back = objects(&s);
    assert_eq!(back.len(), 3);
    let lane_now = back.iter().find(|o| o["id"] == lane.as_str()).unwrap();
    assert_eq!(lane_now["links"][0]["to"], line.as_str());
}

#[test]
fn links_survive_the_project_file() {
    let (mut s, [line, edge, _]) = street();
    s.run("link.add", &json!({ "kind": "boundary", "to": line })).unwrap();
    s.run("link.add", &json!({ "kind": "boundary", "to": edge })).unwrap();
    let mut t = open();
    t.project_load(&s.project_json(), false).unwrap();
    assert_eq!(links(&t, 2), links(&s, 2));
    let _: Value = serde_json::from_str(&t.project_json()).unwrap();
}
