use alidian_core::draw::geom;
use alidian_core::draw::ops::{merge_lines, union};
use glam::{DVec2, DVec3};

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn square(x: f64, y: f64, side: f64, z: f64) -> Vec<DVec3> {
    vec![v(x, y, z), v(x + side, y, z), v(x + side, y + side, z), v(x, y + side, z)]
}

fn plan_area(p: &[DVec3]) -> f64 {
    geom::area(&p.iter().map(|q| q.truncate()).collect::<Vec<DVec2>>())
}

#[test]
fn lines_meeting_end_to_end_merge_in_either_direction() {
    let a = vec![v(0.0, 0.0, 1.0), v(5.0, 0.0, 1.0)];
    let b = vec![v(5.0, 0.0, 1.0), v(5.0, 5.0, 2.0)];
    assert_eq!(merge_lines(&a, &b, 0.1).unwrap(), [v(0.0, 0.0, 1.0), v(5.0, 0.0, 1.0), v(5.0, 5.0, 2.0)]);
    // The second drawn the other way round, and the pair given the other way round.
    let back: Vec<DVec3> = b.iter().rev().copied().collect();
    assert_eq!(merge_lines(&a, &back, 0.1).unwrap().len(), 3);
    assert_eq!(merge_lines(&back, &a, 0.1).unwrap(), [v(5.0, 5.0, 2.0), v(5.0, 0.0, 1.0), v(0.0, 0.0, 1.0)]);
    // Ends a hair apart are joined by a short segment.
    let near = vec![v(5.05, 0.0, 1.0), v(9.0, 0.0, 1.0)];
    assert_eq!(merge_lines(&a, &near, 0.1).unwrap().len(), 4);
    let far = vec![v(7.0, 0.0, 1.0), v(9.0, 0.0, 1.0)];
    let refused = merge_lines(&a, &far, 0.1).unwrap_err();
    assert!(refused.contains("2.00 m apart"), "{refused}");
}

#[test]
fn overlapping_polygons_union_and_apart_ones_are_refused() {
    let joined = union(&[square(0.0, 0.0, 4.0, 1.0), square(2.0, 2.0, 4.0, 1.0)]).unwrap();
    assert!((plan_area(&joined) - 28.0).abs() < 1e-9, "16 + 16 - 4");
    assert!(joined.iter().all(|p| (p.z - 1.0).abs() < 1e-9), "heights come from the outlines");
    // Clockwise and anticlockwise outlines join alike.
    let mut clockwise = square(2.0, 2.0, 4.0, 1.0);
    clockwise.reverse();
    assert!((plan_area(&union(&[square(0.0, 0.0, 4.0, 1.0), clockwise]).unwrap()) - 28.0).abs() < 1e-9);

    let apart = union(&[square(0.0, 0.0, 1.0, 0.0), square(5.0, 5.0, 1.0, 0.0)]).unwrap_err();
    assert!(apart.contains("do not touch"), "{apart}");
    // Four squares round a hole make a ring, which a polygon cannot hold.
    let ring = union(&[square(0.0, 0.0, 3.0, 0.0), square(3.0, 0.0, 3.0, 0.0), square(3.0, 3.0, 3.0, 0.0), vec![v(0.0, 3.0, 0.0), v(3.0, 3.0, 0.0), v(3.0, 6.0, 0.0), v(0.0, 6.0, 0.0)], square(1.0, 1.0, 0.5, 0.0)]);
    assert!(ring.is_ok(), "no hole when the middle is covered");
    let holed = union(&[vec![v(0.0, 0.0, 0.0), v(6.0, 0.0, 0.0), v(6.0, 2.0, 0.0), v(0.0, 2.0, 0.0)], vec![v(0.0, 4.0, 0.0), v(6.0, 4.0, 0.0), v(6.0, 6.0, 0.0), v(0.0, 6.0, 0.0)], vec![v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), v(2.0, 6.0, 0.0), v(0.0, 6.0, 0.0)], vec![v(4.0, 0.0, 0.0), v(6.0, 0.0, 0.0), v(6.0, 6.0, 0.0), v(4.0, 6.0, 0.0)]]);
    assert!(holed.unwrap_err().contains("hole"));
}

// --- in the view -------------------------------------------------------------

mod draw_common;
use alidian_core::keymap::SHIFT;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::json;

fn polygon(s: &mut Session, corners: &[[f64; 3]]) {
    key(s, "o");
    for p in corners {
        click(s, *p);
    }
    key(s, "Enter");
}

fn area_sum(s: &Session) -> f64 {
    objects(s).iter().map(|o| o["area"].as_f64().unwrap()).sum()
}

#[test]
fn cutting_a_line_gives_two_that_meet() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    assert!(key(&mut s, "x"));
    click(&mut s, at(5.0, 4.0, 0.0));
    let all = objects(&s);
    assert_eq!(all.len(), 2, "{}", message(&s));
    // The two pieces meet exactly, where the pointer was.
    assert_eq!(corner(&all[0], 1), corner(&all[1], 0));
    assert!(near(corner(&all[0], 1), at(5.0, 4.0, 0.0), 1e-4), "{:?}", corner(&all[0], 1));
    assert!(near(corner(&all[1], 1), at(14.0, 4.0, 0.0), 1e-9));
    assert_eq!(steps(&s).last().map(String::as_str), Some("Cut line"));
}

#[test]
fn cutting_a_polygon_twice_crossed_gives_two_covering_it() {
    let mut s = open();
    polygon(&mut s, &[at(2.0, 2.0, 0.0), at(12.0, 2.0, 0.0), at(12.0, 10.0, 0.0), at(2.0, 10.0, 0.0)]);
    key(&mut s, "x");
    click(&mut s, at(7.0, 0.0, 0.0));
    click(&mut s, at(7.0, 12.0, 0.0));
    assert_eq!(objects(&s).len(), 2, "{}", message(&s));
    assert!((area_sum(&s) - 80.0).abs() < 1e-6, "{}", area_sum(&s));
    assert_eq!(steps(&s).last().map(String::as_str), Some("Cut polygon"));
}

#[test]
fn a_cut_that_crosses_once_or_three_times_is_refused() {
    let mut s = open();
    polygon(&mut s, &[at(2.0, 2.0, 0.0), at(12.0, 2.0, 0.0), at(12.0, 10.0, 0.0), at(2.0, 10.0, 0.0)]);
    key(&mut s, "x");
    click(&mut s, at(7.0, 0.0, 0.0));
    click(&mut s, at(7.0, 6.0, 0.0));
    assert_eq!(objects(&s).len(), 1);
    assert!(message(&s).contains("exactly twice"), "{}", message(&s));
    assert_eq!(steps(&s), ["Draw polygon"]);
}

#[test]
fn lines_meeting_end_to_end_merge_in_the_view() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(8.0, 4.0, 0.0)]);
    // The second runs the other way and ends where the first ends.
    draw_line(&mut s, &[at(14.0, 4.0, 0.0), at(8.0, 4.0, 0.0)]);
    key(&mut s, "v");
    shift_click(&mut s, at(3.5, 4.0, 0.0));
    assert_eq!(draw(&s)["selected"].as_array().unwrap().len(), 2);
    assert!(key(&mut s, "m"));
    let all = objects(&s);
    assert_eq!(all.len(), 1, "{}", message(&s));
    assert_eq!(all[0]["corners"], 3);
    assert!((all[0]["length"].as_f64().unwrap() - 12.0).abs() < 1e-9);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Join lines"));
}

#[test]
fn polygons_union_in_the_view_and_apart_ones_are_refused() {
    let mut s = open();
    polygon(&mut s, &[at(2.0, 2.0, 0.0), at(8.0, 2.0, 0.0), at(8.0, 8.0, 0.0), at(2.0, 8.0, 0.0)]);
    polygon(&mut s, &[at(6.0, 6.0, 0.0), at(12.0, 6.0, 0.0), at(12.0, 12.0, 0.0), at(6.0, 12.0, 0.0)]);
    key(&mut s, "v");
    shift_click(&mut s, at(3.5, 2.0, 0.0));
    key(&mut s, "m");
    let all = objects(&s);
    assert_eq!(all.len(), 1, "{}", message(&s));
    assert!((all[0]["area"].as_f64().unwrap() - 68.0).abs() < 1e-6);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Join polygons"));

    let mut s = open();
    polygon(&mut s, &[at(1.0, 1.0, 0.0), at(4.0, 1.0, 0.0), at(4.0, 4.0, 0.0), at(1.0, 4.0, 0.0)]);
    polygon(&mut s, &[at(10.0, 10.0, 0.0), at(14.0, 10.0, 0.0), at(14.0, 14.0, 0.0), at(10.0, 14.0, 0.0)]);
    key(&mut s, "v");
    shift_click(&mut s, at(2.5, 1.0, 0.0));
    key(&mut s, "m");
    assert_eq!(objects(&s).len(), 2);
    assert!(!message(&s).is_empty());
    assert_eq!(steps(&s).len(), 2);
}

#[test]
fn copies_are_selected_and_named() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    assert!(ctrl(&mut s, "d"));
    let all = objects(&s);
    assert_eq!(all.len(), 2);
    assert_eq!(all[1]["name"], "Line 1 copy");
    assert_eq!(all[1]["points"], all[0]["points"]);
    assert_eq!(draw(&s)["selected"][0], all[1]["id"]);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Copy"));
}

#[test]
fn offset_keeps_heights_and_distance() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    let distance = widget(&panel(&s, "draw"), "Offset distance (m)").expect("an offset distance field");
    press(&mut s, &distance, Some(json!(2.0))).unwrap();
    assert!(key_with(&mut s, "O", SHIFT));
    let all = objects(&s);
    assert_eq!(all.len(), 2, "{}", message(&s));
    assert_eq!(all[1]["name"], "Line 1 offset");
    // To the left of the way the line runs: two metres north.
    assert!(near(corner(&all[1], 0), at(2.0, 6.0, 0.0), 1e-9) && near(corner(&all[1], 1), at(14.0, 6.0, 0.0), 1e-9));
    assert_eq!(steps(&s).last().map(String::as_str), Some("Offset"));
}

#[test]
fn offset_too_far_inward_is_refused() {
    let mut s = open();
    // A negative offset goes inward, however the polygon was drawn.
    polygon(&mut s, &[at(2.0, 2.0, 0.0), at(6.0, 2.0, 0.0), at(6.0, 6.0, 0.0), at(2.0, 6.0, 0.0)]);
    s.run("draw.offset", &json!({ "distance": -3.0 })).unwrap_err();
    assert_eq!(objects(&s).len(), 1);
    s.run("draw.offset", &json!({ "distance": -1.0 })).unwrap();
    assert!((objects(&s)[1]["area"].as_f64().unwrap() - 4.0).abs() < 1e-9);
}
