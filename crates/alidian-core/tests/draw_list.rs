//! The Draw panel's list of drawn objects: grouped by label, each group a
//! fold that opens and closes, a long group listed fifty at a time. Every
//! object can be reached, however many there are.

mod draw_common;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::{json, Value};

/// A session holding these objects, as a project file would bring them.
fn with(objects: Vec<Value>) -> Session {
    let mut s = open();
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": objects }).to_string(), false).unwrap();
    s
}

fn boxed(id: &str, name: &str, label: Option<&str>) -> Value {
    json!({ "id": id, "name": name, "label": label, "shape": { "kind": "cuboid", "center": at(10.0, 10.0, 1.0), "size": [4.0, 1.8, 1.5], "yaw": 0.0 } })
}

fn line(id: &str, name: &str, label: Option<&str>) -> Value {
    json!({ "id": id, "name": name, "label": label, "shape": { "kind": "polyline", "points": [at(2.0, 2.0, 0.0), at(9.0, 5.0, 0.0)] } })
}

/// `n` boxes of one label: car-000 "Car 1", car-001 "Car 2", ...
fn many(label: &str, title: &str, n: usize) -> Vec<Value> {
    (0..n).map(|i| boxed(&format!("{label}-{i:03}"), &format!("{title} {}", i + 1), Some(label))).collect()
}

/// The folds of the Draw panel's list, in the order shown.
fn folds(s: &Session) -> Vec<Value> {
    panel(s, "draw")["widgets"].as_array().unwrap().iter().filter(|w| w["w"] == "fold").cloned().collect()
}

fn fold(s: &Session, title: &str) -> Value {
    folds(s).into_iter().find(|f| f["label"] == title).unwrap_or_else(|| panic!("a fold called {title}"))
}

/// The objects a fold lists, by name.
fn rows(f: &Value) -> Vec<String> {
    f["items"].as_array().unwrap().iter().filter(|w| w["run"]["id"] == "draw.select").map(|w| w["label"].as_str().unwrap().to_string()).collect()
}

/// The button that lists more of a fold, when it has one.
fn more(f: &Value) -> Option<Value> {
    f["items"].as_array().unwrap().iter().find(|w| w["run"]["id"] == "draw.list_more").cloned()
}

/// Click a fold's title.
fn toggle(s: &mut Session, title: &str) {
    let f = fold(s, title);
    press(s, &f, None).unwrap();
}

fn select(s: &mut Session, id: &str, add: bool) {
    s.run("draw.select", &json!({ "id": id, "add": add })).unwrap();
}

#[test]
fn the_list_is_grouped_in_the_label_lists_order_with_no_label_last() {
    // Made in no particular order; the label list runs car, truck, ..., lane line.
    let s = with(vec![
        line("a", "Sketch", None),
        boxed("b", "Truck A", Some("truck")),
        boxed("c", "Car A", Some("car")),
        line("d", "Centre line", Some("lane_line")),
        boxed("e", "Car B", Some("car")),
        boxed("f", "Truck B", Some("truck")),
        boxed("g", "Car C", Some("car")),
    ]);
    let p = panel(&s, "draw");
    assert_eq!(widget(&p, "Drawn (7)").expect("the list's heading")["w"], "heading");
    let all = folds(&s);
    let titles: Vec<&str> = all.iter().map(|f| f["label"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Car", "Truck", "Lane line", "No label"], "labels with objects only, in the label list's order");
    let counts: Vec<u64> = all.iter().map(|f| f["count"].as_u64().unwrap()).collect();
    assert_eq!(counts, [3, 2, 1, 1]);
    // Inside a group, the order the objects were made in.
    assert_eq!(rows(&all[0]), ["Car A", "Car B", "Car C"]);
    // A group carries its label's colour; "No label" has none.
    assert_eq!(all[0]["rgb"], json!([0x4f, 0x9d, 0xde]));
    assert!(all[3].get("rgb").is_none(), "{}", all[3]);
    assert_eq!(all[0]["note"], "");
}

#[test]
fn a_drawing_of_twenty_starts_open_and_of_twenty_one_closed() {
    let small = with(many("car", "Car", 20));
    let f = fold(&small, "Car");
    assert_eq!(f["open"], true);
    assert_eq!(rows(&f).len(), 20);

    let large = with(many("car", "Car", 21));
    let f = fold(&large, "Car");
    assert_eq!(f["open"], false);
    assert_eq!(f["count"], 21);
    assert!(f["items"].as_array().unwrap().is_empty(), "a closed group sends no rows");
}

#[test]
fn a_group_opens_and_closes_and_the_choice_is_kept() {
    let mut objects = many("car", "Car", 21);
    objects.push(boxed("t", "Truck A", Some("truck")));
    let mut s = with(objects);
    toggle(&mut s, "Car");
    assert_eq!(fold(&s, "Car")["open"], true);
    assert_eq!(rows(&fold(&s, "Car")).len(), 21);
    assert_eq!(fold(&s, "Truck")["open"], false, "the other group is left alone");
    // The choice outlives other work.
    s.run("view.top", &Value::Null).unwrap();
    select(&mut s, "t", false);
    s.run("draw.select_none", &Value::Null).unwrap();
    assert_eq!(fold(&s, "Car")["open"], true);
    toggle(&mut s, "Car");
    assert_eq!(fold(&s, "Car")["open"], false);
    // Said outright, it does not flip.
    for _ in 0..2 {
        s.run("draw.list_fold", &json!({ "label": "car", "open": true })).unwrap();
        assert_eq!(fold(&s, "Car")["open"], true);
    }
    // A choice to close holds in a small drawing too.
    let mut small = with(many("car", "Car", 3));
    toggle(&mut small, "Car");
    assert_eq!(fold(&small, "Car")["open"], false);
}

#[test]
fn an_open_group_lists_fifty_then_show_more_adds_fifty_and_closing_resets() {
    let mut s = with(many("car", "Car", 120));
    toggle(&mut s, "Car");
    let f = fold(&s, "Car");
    assert_eq!(rows(&f).len(), 50);
    assert_eq!(rows(&f)[49], "Car 50");
    let button = more(&f).expect("a button for the rest");
    assert_eq!(button["label"], "Show 50 more");
    press(&mut s, &button, None).unwrap();
    let f = fold(&s, "Car");
    assert_eq!(rows(&f).len(), 100);
    let button = more(&f).expect("a button for the last twenty");
    assert_eq!(button["label"], "Show 20 more");
    press(&mut s, &button, None).unwrap();
    let f = fold(&s, "Car");
    assert_eq!(rows(&f).len(), 120);
    assert_eq!(rows(&f)[119], "Car 120");
    assert!(more(&f).is_none(), "nothing is left to show");
    // Closed and opened again, it is back to fifty.
    toggle(&mut s, "Car");
    toggle(&mut s, "Car");
    assert_eq!(rows(&fold(&s, "Car")).len(), 50);
}

#[test]
fn show_more_never_passes_the_groups_count() {
    let mut s = with(many("car", "Car", 60));
    s.run("draw.list_fold", &json!({ "label": "car", "open": true })).unwrap();
    for _ in 0..5 {
        s.run("draw.list_more", &json!({ "label": "car" })).unwrap();
    }
    assert_eq!(rows(&fold(&s, "Car")).len(), 60);
    // Ten of them copied, the group is longer: what was asked for was sixty, not three hundred.
    select(&mut s, "car-000", false);
    for i in 1..10 {
        select(&mut s, &format!("car-{i:03}"), true);
    }
    s.run("draw.clone", &Value::Null).unwrap();
    let f = fold(&s, "Car");
    assert_eq!(f["count"], 70);
    assert_eq!(rows(&f).len(), 60);
    assert_eq!(more(&f).unwrap()["label"], "Show 10 more");
}

#[test]
fn one_selected_object_opens_its_group_and_is_listed_beyond_the_rows() {
    let mut objects = many("car", "Car", 120);
    objects.extend(many("truck", "Truck", 2));
    let mut s = with(objects);
    assert_eq!(fold(&s, "Car")["open"], false);
    select(&mut s, "car-099", false);
    let f = fold(&s, "Car");
    assert_eq!(f["open"], true, "the selection opens its group");
    assert_eq!(f["note"], "1 selected");
    let listed = rows(&f);
    assert_eq!(listed.len(), 51, "fifty and the selected one");
    assert_eq!(listed[50], "Car 100");
    let last = f["items"].as_array().unwrap().iter().filter(|w| w["run"]["id"] == "draw.select").next_back().cloned().unwrap();
    assert_eq!(last["pressed"], true);
    assert_eq!(more(&f).unwrap()["label"], "Show 50 more");
    assert_eq!(fold(&s, "Truck")["open"], false);
    // One within the rows shown is pressed where it stands.
    select(&mut s, "car-002", false);
    let f = fold(&s, "Car");
    assert_eq!(rows(&f).len(), 50);
    assert_eq!(f["items"][2]["pressed"], true);
    // Nothing selected: the group is as the person left it, closed.
    s.run("draw.select_none", &Value::Null).unwrap();
    assert_eq!(fold(&s, "Car")["open"], false);
    assert_eq!(fold(&s, "Car")["note"], "");
}

#[test]
fn closing_over_the_selected_object_holds_until_another_is_selected() {
    let mut s = with(many("car", "Car", 30));
    select(&mut s, "car-005", false);
    assert_eq!(fold(&s, "Car")["open"], true);
    toggle(&mut s, "Car");
    assert_eq!(fold(&s, "Car")["open"], false, "the title closes a group the selection opened");
    assert_eq!(fold(&s, "Car")["note"], "1 selected");
    s.run("view.top", &Value::Null).unwrap();
    assert_eq!(fold(&s, "Car")["open"], false, "and it stays closed");
    select(&mut s, "car-006", false);
    assert_eq!(fold(&s, "Car")["open"], true, "another object opens it again");
    select(&mut s, "car-005", false);
    assert_eq!(fold(&s, "Car")["open"], true, "as does the first, selected afresh");
}

#[test]
fn several_selected_open_nothing_and_the_titles_count_them() {
    let mut objects = many("car", "Car", 30);
    objects.extend(many("truck", "Truck", 2));
    let mut s = with(objects);
    select(&mut s, "car-001", false);
    select(&mut s, "car-002", true);
    select(&mut s, "truck-000", true);
    assert_eq!(fold(&s, "Car")["open"], false);
    assert_eq!(fold(&s, "Car")["note"], "2 selected");
    assert_eq!(fold(&s, "Truck")["open"], false);
    assert_eq!(fold(&s, "Truck")["note"], "1 selected");
    // Everything selected lists nothing more than before.
    s.run("draw.select_all", &Value::Null).unwrap();
    assert!(folds(&s).iter().all(|f| f["open"] == false && f["items"].as_array().unwrap().is_empty()));
    assert_eq!(fold(&s, "Car")["note"], "30 selected");
}

#[test]
fn a_label_gone_from_the_list_leaves_its_objects_under_no_label() {
    let mut s = with(vec![boxed("c", "Car A", Some("car")), boxed("g", "Ghost A", Some("ghost")), line("l", "Sketch", None)]);
    let all = folds(&s);
    let titles: Vec<&str> = all.iter().map(|f| f["label"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Car", "No label"]);
    assert_eq!(rows(&all[1]), ["Ghost A", "Sketch"]);
    // "No label" is the group named by no label at all.
    press(&mut s, &all[1], None).unwrap();
    assert_eq!(fold(&s, "No label")["open"], false);
    s.run("draw.list_fold", &json!({})).unwrap();
    assert_eq!(fold(&s, "No label")["open"], true);
}

#[test]
fn a_fold_for_a_label_not_in_the_list_is_refused() {
    let mut s = with(many("car", "Car", 21));
    assert_eq!(s.run("draw.list_fold", &json!({ "label": "ghost" })).unwrap_err(), "There is no such label.");
    assert_eq!(s.run("draw.list_more", &json!({ "label": "ghost" })).unwrap_err(), "There is no such label.");
    assert_eq!(fold(&s, "Car")["open"], false, "nothing changed");
}

#[test]
fn nothing_drawn_shows_no_list() {
    let s = open();
    assert!(folds(&s).is_empty());
    let p = panel(&s, "draw");
    assert!(p["widgets"].as_array().unwrap().iter().all(|w| !w["text"].as_str().unwrap_or("").starts_with("Drawn")));
}

/// A line across the yard, this far up it.
fn across(id: &str, name: &str, label: Option<&str>, y: f64) -> Value {
    json!({ "id": id, "name": name, "label": label, "shape": { "kind": "polyline", "points": [at(2.0, y, 0.0), at(14.0, y, 0.0)] } })
}

#[test]
fn a_click_in_the_view_opens_the_group_and_a_click_on_nothing_lets_it_open_afresh() {
    let mut s = with(vec![across("centre", "Centre line", Some("lane_line"), 4.0), across("sketch", "Sketch", None, 12.0)]);
    assert!(key(&mut s, "v"), "the edit tool");
    click(&mut s, at(5.0, 4.0, 0.0));
    let f = fold(&s, "Lane line");
    assert_eq!(f["note"], "1 selected");
    assert_eq!(f["items"][0]["pressed"], true, "the object clicked in the view is pressed in its group");
    toggle(&mut s, "Lane line");
    assert_eq!(fold(&s, "Lane line")["open"], false);
    // A click on nothing lets go of it; chosen again, its group opens.
    click(&mut s, at(8.0, 8.0, 0.0));
    assert_eq!(fold(&s, "Lane line")["note"], "");
    select(&mut s, "centre", false);
    assert_eq!(fold(&s, "Lane line")["open"], true);
}

#[test]
fn escape_lets_go_of_the_object_a_group_was_closed_over() {
    let mut s = with(many("car", "Car", 30));
    assert!(key(&mut s, "v"), "the edit tool");
    select(&mut s, "car-005", false);
    toggle(&mut s, "Car");
    assert_eq!(fold(&s, "Car")["open"], false);
    assert!(key(&mut s, "Escape"));
    assert_eq!(fold(&s, "Car")["note"], "", "Escape lets go of the selection");
    select(&mut s, "car-005", false);
    assert_eq!(fold(&s, "Car")["open"], true, "selected afresh, it opens its group");
}

#[test]
fn another_project_opened_starts_its_list_afresh() {
    let mut s = with(vec![line("a", "Sketch 1", None), line("b", "Sketch 2", None)]);
    toggle(&mut s, "No label");
    assert_eq!(fold(&s, "No label")["open"], false);
    // What was closed, and what was asked for, belonged to the other drawing.
    let three = vec![line("x", "Edge 1", None), line("y", "Edge 2", None), line("z", "Edge 3", None)];
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": three }).to_string(), false).unwrap();
    let f = fold(&s, "No label");
    assert_eq!(f["open"], true, "a small drawing lists what it holds");
    assert_eq!(rows(&f), ["Edge 1", "Edge 2", "Edge 3"]);

    let mut s = with(many("car", "Car", 120));
    s.run("draw.list_fold", &json!({ "label": "car", "open": true })).unwrap();
    s.run("draw.list_more", &json!({ "label": "car" })).unwrap();
    assert_eq!(rows(&fold(&s, "Car")).len(), 100);
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": many("car", "Car", 120) }).to_string(), false).unwrap();
    assert_eq!(fold(&s, "Car")["open"], false, "a large one opens as a short list of kinds");
}
