//! A tablet may have no keyboard: what Enter and Backspace do with a
//! measuring or drawing tool in hand is also on a button in its panel.

mod draw_common;

use draw_common::*;
use serde_json::Value;

fn measure_topic(s: &alidian_core::session::Session) -> Value {
    serde_json::from_str(&s.snapshot("measure")).unwrap()
}

fn buttons(s: &alidian_core::session::Session, panel_id: &str, group: &str) -> Vec<String> {
    group_buttons(&panel(s, panel_id), group)
}

fn enabled(s: &alidian_core::session::Session, panel_id: &str, label: &str) -> bool {
    widget(&panel(s, panel_id), label).is_some_and(|w| w["disabled"] != true)
}

#[test]
fn a_path_being_measured_is_finished_and_taken_back_with_buttons() {
    let mut s = open();
    s.run("measure.path", &Value::Null).unwrap();
    assert!(widget(&panel(&s, "measure"), "The measurement being made").is_none(), "no buttons before a point is placed");

    click(&mut s, at(2.0, 2.0, 0.0));
    assert_eq!(buttons(&s, "measure", "The measurement being made"), ["Finish", "Back a point"]);
    assert!(!enabled(&s, "measure", "Finish"), "one point is no path");

    click(&mut s, at(8.0, 2.0, 0.0));
    click(&mut s, at(8.0, 9.0, 0.0));
    let back = widget(&panel(&s, "measure"), "Back a point").unwrap();
    press(&mut s, &back, None).unwrap();
    assert_eq!(measure_topic(&s)["draft"]["points"], 2);

    let finish = widget(&panel(&s, "measure"), "Finish").unwrap();
    assert!(finish["disabled"] != true);
    press(&mut s, &finish, None).unwrap();
    let measured = measure_topic(&s);
    assert_eq!(measured["items"][0]["kind"], "path");
    assert_eq!(measured["items"][0]["values"][0]["text"], "6.000 m");
    assert!(widget(&panel(&s, "measure"), "The measurement being made").is_none(), "the buttons go with the draft");
}

#[test]
fn a_distance_has_only_back_a_point_it_finishes_itself() {
    let mut s = open();
    s.run("measure.distance", &Value::Null).unwrap();
    click(&mut s, at(2.0, 2.0, 0.0));
    assert_eq!(buttons(&s, "measure", "The measurement being made"), ["Back a point"]);
}

#[test]
fn back_a_point_with_nothing_placed_says_so() {
    let mut s = open();
    assert!(s.run("measure.back", &Value::Null).is_err());
    s.run("measure.area", &Value::Null).unwrap();
    assert!(s.run("measure.back", &Value::Null).is_err());
    assert!(s.run("draw.back", &Value::Null).is_err());
}

#[test]
fn a_line_being_drawn_is_finished_and_taken_back_with_buttons() {
    let mut s = open();
    s.run("draw.polyline", &Value::Null).unwrap();
    click(&mut s, at(2.0, 2.0, 0.0));
    assert_eq!(buttons(&s, "draw", "The drawing being made"), ["Finish", "Back a point"]);
    assert!(!enabled(&s, "draw", "Finish"), "one point is no line");

    click(&mut s, at(8.0, 2.0, 0.0));
    click(&mut s, at(8.0, 9.0, 0.0));
    let back = widget(&panel(&s, "draw"), "Back a point").unwrap();
    press(&mut s, &back, None).unwrap();
    let finish = widget(&panel(&s, "draw"), "Finish").unwrap();
    press(&mut s, &finish, None).unwrap();
    let drawn = objects(&s);
    assert_eq!(drawn.len(), 1);
    assert_eq!(drawn[0]["points"].as_array().map(Vec::len), Some(2), "the third point was taken back");
    assert!(widget(&panel(&s, "draw"), "The drawing being made").is_none());
}

#[test]
fn a_polygon_can_be_finished_from_three_corners() {
    let mut s = open();
    s.run("draw.polygon", &Value::Null).unwrap();
    click(&mut s, at(2.0, 2.0, 0.0));
    click(&mut s, at(8.0, 2.0, 0.0));
    assert!(!enabled(&s, "draw", "Finish"));
    click(&mut s, at(8.0, 9.0, 0.0));
    assert!(enabled(&s, "draw", "Finish"));
    let finish = widget(&panel(&s, "draw"), "Finish").unwrap();
    press(&mut s, &finish, None).unwrap();
    assert_eq!(objects(&s).len(), 1);
}
