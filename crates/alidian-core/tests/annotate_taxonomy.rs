//! The label list: what can be labelled, how it looks, and its file.

use alidian_core::annotate::{Geometry, Taxonomy};
use serde_json::{json, Value};
use std::collections::HashSet;

#[test]
fn the_driving_taxonomy_covers_boxes_lines_polygons_and_points() {
    let t = Taxonomy::driving();
    for g in [Geometry::Box, Geometry::Line, Geometry::Polygon, Geometry::Points] {
        assert!(t.classes.iter().any(|c| c.geometry == g), "{g:?}");
    }
    let ids: HashSet<&str> = t.classes.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), t.classes.len(), "ids are unique");
    let colours: HashSet<[u8; 3]> = t.classes.iter().map(|c| c.color).collect();
    assert_eq!(colours.len(), t.classes.len(), "every class has its own colour");
    let car = t.find("car").expect("a car class");
    assert_eq!((car.name.as_str(), car.geometry), ("Car", Geometry::Box));
    assert!(car.size.is_some() && !car.attrs.is_empty());
    let lane = t.find("lane").expect("a lane class");
    assert!(lane.links.iter().any(|r| r.kind == "boundary" && r.to.contains(&"lane_line".to_string())));
}

#[test]
fn a_taxonomy_round_trips_and_a_damaged_one_is_refused_with_a_reason() {
    let t = Taxonomy::driving();
    assert_eq!(Taxonomy::from_json(&t.to_json()).unwrap(), t);
    let edited = |edit: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(&t.to_json()).unwrap();
        edit(&mut v);
        Taxonomy::from_json(&v.to_string())
    };
    let twice = edited(&|v| v["classes"][1]["id"] = v["classes"][0]["id"].clone()).unwrap_err();
    assert!(twice.contains("twice"), "{twice}");
    let shape = edited(&|v| v["classes"][0]["geometry"] = json!("sphere")).unwrap_err();
    assert!(shape.contains("sphere"), "{shape}");
    let colour = edited(&|v| v["classes"][0]["color"] = json!("#12345")).unwrap_err();
    assert!(colour.contains("colour"), "{colour}");
    let link = edited(&|v| v["classes"][0]["links"] = json!([{ "kind": "boundary", "to": ["nothing"] }])).unwrap_err();
    assert!(link.contains("nothing"), "{link}");
    let size = edited(&|v| v["classes"][0]["size"] = json!([[6.0, 3.0], [1.0, 2.0], [1.0, 2.0]])).unwrap_err();
    assert!(size.contains("size"), "{size}");
    for text in ["", "[1, 2]", "{ \"alidian\": \"project\", \"classes\": [] }", "not json"] {
        assert!(Taxonomy::from_json(text).is_err(), "{text}");
    }
    // A field a later version adds does not stop the list being read.
    assert!(edited(&|v| v["classes"][0]["icon"] = json!("car.svg")).is_ok());
}

// --- labels on drawn objects ---------------------------------------------------

mod draw_common;
use draw_common::*;

fn label_of(s: &alidian_core::session::Session, i: usize) -> (Option<String>, String) {
    let o = &objects(s)[i];
    (o["label"].as_str().map(str::to_string), o["name"].as_str().unwrap_or("").to_string())
}

fn draw_box(s: &mut alidian_core::session::Session, x: f64) {
    key(s, "b");
    for p in [at(x, 4.0, 0.0), at(x + 4.0, 4.0, 0.0), at(x + 4.0, 6.0, 0.0)] {
        click(s, p);
    }
}

#[test]
fn new_objects_take_the_picked_class_of_their_geometry() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    draw_box(&mut s, 2.0);
    assert_eq!(label_of(&s, 0), (Some("car".into()), "Car 1".into()));
    // With the box tool in hand, 2 picks the second box label.
    assert!(key(&mut s, "2"));
    draw_box(&mut s, 10.0);
    assert_eq!(label_of(&s, 1), (Some("truck".into()), "Truck 1".into()));
    s.run("label.pick", &json!({ "id": "lane_line" })).unwrap();
    draw_line(&mut s, &[at(2.0, 12.0, 0.0), at(14.0, 12.0, 0.0)]);
    assert_eq!(label_of(&s, 2), (Some("lane_line".into()), "Lane line 1".into()));
    // No polygon label picked: an unlabelled polygon.
    key(&mut s, "o");
    for p in [at(2.0, 15.0, 0.0), at(8.0, 15.0, 0.0), at(8.0, 19.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    assert_eq!(label_of(&s, 3), (None, "Polygon 1".into()));
    // 0 puts the label down again.
    key(&mut s, "b");
    assert!(key(&mut s, "0"));
    draw_box(&mut s, 15.0);
    assert_eq!(label_of(&s, 4).0, None);
}

#[test]
fn assigning_a_class_of_another_geometry_is_refused() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    let refused = s.run("label.assign", &json!({ "id": "car" })).unwrap_err();
    assert!(refused.contains("box"), "{refused}");
    s.run("label.assign", &json!({ "id": "lane_line" })).unwrap();
    let line = &objects(&s)[0];
    assert_eq!(line["label"], "lane_line");
    // The form's defaults come with the label.
    assert_eq!(line["attrs"]["type"], "Solid");
    assert_eq!(steps(&s).last().map(String::as_str), Some("Label as Lane line"));
}

#[test]
fn a_class_in_use_cannot_be_deleted() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    draw_box(&mut s, 2.0);
    let refused = s.run("label.class_delete", &json!({ "id": "car" })).unwrap_err();
    assert!(refused.contains("1 object"), "{refused}");
    key(&mut s, "Delete");
    s.run("label.class_delete", &json!({ "id": "car" })).unwrap();
    let labels: Value = serde_json::from_str(&s.snapshot("labels")).unwrap();
    assert!(labels["classes"].as_array().unwrap().iter().all(|c| c["id"] != "car"));
}

#[test]
fn older_projects_without_labels_still_open() {
    let older = json!({ "alidian": "project", "version": 1, "objects": [{ "id": "a-1", "name": "Line 1", "shape": { "kind": "polyline", "points": [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0]] } }], "history": ["Draw line"] });
    let mut s = open();
    s.project_load(&older.to_string(), false).unwrap();
    assert_eq!(label_of(&s, 0), (None, "Line 1".into()));
    let labels: Value = serde_json::from_str(&s.snapshot("labels")).unwrap();
    assert!(labels["classes"].as_array().unwrap().len() >= 10, "the label list stays");
}

#[test]
fn labels_and_the_label_list_travel_in_the_project() {
    let mut a = open();
    a.run("label.class_set", &json!({ "id": "car", "field": "name", "value": "Saloon" })).unwrap();
    a.run("label.pick", &json!({ "id": "car" })).unwrap();
    draw_box(&mut a, 2.0);
    let mut b = open();
    b.project_load(&a.project_json(), false).unwrap();
    assert_eq!(label_of(&b, 0), (Some("car".into()), "Saloon 1".into()));
    let labels: Value = serde_json::from_str(&b.snapshot("labels")).unwrap();
    assert!(labels["classes"].as_array().unwrap().iter().any(|c| c["id"] == "car" && c["name"] == "Saloon"));
}

#[test]
fn object_colours_follow_their_class() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    draw_box(&mut s, 2.0);
    s.run("draw.select_none", &Value::Null).unwrap();
    let colours = |s: &alidian_core::session::Session| s.draw_overlay(0).tris.iter().map(|v| v.rgba).collect::<std::collections::HashSet<_>>();
    assert!(colours(&s).contains(&[79, 157, 222, 255]), "the car label's colour");
    s.run("label.class_set", &json!({ "id": "car", "field": "color", "value": "#ff2000" })).unwrap();
    assert!(colours(&s).contains(&[255, 32, 0, 255]));
    assert!(s.run("label.class_set", &json!({ "id": "car", "field": "color", "value": "red" })).is_err());
}

#[test]
fn the_labels_panel_picks_by_geometry() {
    let mut s = open();
    key(&mut s, "b");
    let p = panel(&s, "labels");
    let boxes = widget(&p, "Boxes").expect("a group of box labels");
    let names: Vec<&str> = boxes["options"].as_array().unwrap().iter().map(|o| o["label"].as_str().unwrap()).collect();
    assert_eq!(&names[..3], ["No label", "Car", "Truck"]);
    let car = boxes["options"].as_array().unwrap().iter().find(|o| o["label"] == "Car").unwrap().clone();
    s.run(car["run"]["id"].as_str().unwrap(), &car["run"]["args"]).unwrap();
    let boxes = widget(&panel(&s, "labels"), "Boxes").unwrap();
    assert_eq!(boxes["options"].as_array().unwrap().iter().find(|o| o["on"] == true).unwrap()["label"], "Car");
}
