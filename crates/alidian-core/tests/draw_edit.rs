//! Selecting objects and corners with the edit tool, and dragging, adding
//! and deleting corners.

mod draw_common;
use alidian_core::keymap::SHIFT;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::Value;

fn selected(s: &Session) -> Vec<String> {
    draw(s)["selected"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect()
}

fn id(s: &Session, i: usize) -> String {
    objects(s)[i]["id"].as_str().unwrap().to_string()
}

/// Two lines across the yard, the second one selected, and the edit tool in hand.
fn two_lines() -> Session {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    draw_line(&mut s, &[at(2.0, 12.0, 0.0), at(14.0, 12.0, 0.0)]);
    assert!(key(&mut s, "v"));
    assert_eq!(draw(&s)["tool"], "Edit");
    s
}

#[test]
fn click_selects_and_shift_adds() {
    let mut s = two_lines();
    // A quarter of the way along, away from corners and middle handles.
    click(&mut s, at(5.0, 4.0, 0.0));
    assert_eq!(selected(&s), [id(&s, 0)]);
    shift_click(&mut s, at(5.0, 12.0, 0.0));
    assert_eq!(selected(&s).len(), 2);
    shift_click(&mut s, at(5.0, 4.0, 0.0));
    assert_eq!(selected(&s), [id(&s, 1)]);
    click(&mut s, at(8.0, 8.0, 0.0));
    assert!(selected(&s).is_empty());
    // Escape lets go of the selection first, then puts the tool down.
    click(&mut s, at(5.0, 4.0, 0.0));
    key(&mut s, "Escape");
    assert!(selected(&s).is_empty());
    assert_eq!(draw(&s)["tool"], "Edit");
    key(&mut s, "Escape");
    assert!(draw(&s)["tool"].is_null());
}

#[test]
fn dragging_a_vertex_moves_it_in_one_step() {
    let mut s = two_lines();
    let yaw = s.camera.yaw;
    drag_world(&mut s, at(14.0, 12.0, 0.0), at(15.0, 16.0, 0.0));
    let line = &objects(&s)[1];
    assert!(near(corner(line, 1), at(15.0, 16.0, 0.0), 1e-3), "{:?}", corner(line, 1));
    assert!(near(corner(line, 0), at(2.0, 12.0, 0.0), 1e-9), "the other end stays");
    assert_eq!(s.camera.yaw, yaw, "the view did not turn");
    assert_eq!(steps(&s).last().map(String::as_str), Some("Move corners"));
    assert_eq!(steps(&s).len(), 3);
    ctrl(&mut s, "z");
    assert!(near(corner(&objects(&s)[1], 1), at(14.0, 12.0, 0.0), 1e-9));
}

#[test]
fn several_corners_move_together() {
    let mut s = two_lines();
    // Shift-press on the second end chooses it as well as the first.
    click(&mut s, at(2.0, 12.0, 0.0));
    let xy = on_screen(&s, at(14.0, 12.0, 0.0));
    click_xy(&mut s, xy, SHIFT);
    assert_eq!(draw(&s)["vertices"], 2);
    drag_world(&mut s, at(2.0, 12.0, 0.0), at(2.0, 14.0, 0.0));
    let line = &objects(&s)[1];
    assert!(near(corner(line, 0), at(2.0, 14.0, 0.0), 1e-3) && near(corner(line, 1), at(14.0, 14.0, 0.0), 1e-3));
    assert_eq!(steps(&s).len(), 3);
}

#[test]
fn the_middle_handle_inserts_a_vertex() {
    let mut s = two_lines();
    click(&mut s, at(8.0, 12.0, 0.0));
    let line = &objects(&s)[1];
    assert_eq!(line["corners"], 3);
    assert!(near(corner(line, 1), at(8.0, 12.0, 0.0), 1e-9));
    assert_eq!(steps(&s).last().map(String::as_str), Some("Insert corner"));
    // Dragging a middle handle puts a corner in where it is let go.
    drag_world(&mut s, at(11.0, 12.0, 0.0), at(11.0, 15.0, 0.0));
    let line = &objects(&s)[1];
    assert_eq!(line["corners"], 4);
    assert!(near(corner(line, 2), at(11.0, 15.0, 0.0), 1e-3), "{:?}", corner(line, 2));
    assert_eq!(steps(&s).len(), 4);
}

#[test]
fn deleting_vertices_keeps_shapes_valid() {
    let mut s = open();
    key(&mut s, "o");
    for p in [at(2.0, 2.0, 0.0), at(12.0, 2.0, 0.0), at(12.0, 10.0, 0.0), at(2.0, 10.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    key(&mut s, "v");
    click(&mut s, at(12.0, 10.0, 0.0));
    assert_eq!(draw(&s)["vertices"], 1);
    key(&mut s, "Delete");
    assert_eq!(objects(&s)[0]["corners"], 3);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Delete corners"));
    // A polygon left with two corners is no polygon: it goes, and the reason is said.
    click(&mut s, at(2.0, 10.0, 0.0));
    key(&mut s, "Delete");
    assert!(objects(&s).is_empty());
    assert!(message(&s).contains("too few corners"), "{}", message(&s));
    ctrl(&mut s, "z");
    assert_eq!(objects(&s)[0]["corners"], 3);
}

#[test]
fn a_drag_that_starts_off_a_handle_still_turns_the_view() {
    let mut s = two_lines();
    let before: Vec<Value> = objects(&s);
    let yaw = s.camera.yaw;
    drag_world(&mut s, at(8.0, 8.0, 0.0), at(16.0, 8.0, 0.0));
    assert!((s.camera.yaw - yaw).abs() > 0.05);
    assert_eq!(objects(&s), before);
}
