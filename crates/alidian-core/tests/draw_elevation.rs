//! Heights of drawn corners: set by number, taken from the ground, flattened
//! to a plane, and the height along a line as a chart.

mod draw_common;
use alidian_core::keymap::SHIFT;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::json;

fn set_height(s: &mut Session, z: f64) {
    let field = widget(&panel(s, "draw"), "Height (m)").expect("a height field");
    press(s, &field, Some(json!(z))).unwrap();
}

#[test]
fn z_set_changes_only_selected_vertices() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(8.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    key(&mut s, "v");
    click(&mut s, at(8.0, 4.0, 0.0));
    assert_eq!(draw(&s)["vertices"], 1);
    set_height(&mut s, CORNER[2] + 2.5);
    let line = &objects(&s)[0];
    assert_eq!([corner(line, 0)[2], corner(line, 1)[2], corner(line, 2)[2]], [CORNER[2], CORNER[2] + 2.5, CORNER[2]]);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Set height"));
    // With the whole line chosen, every corner moves.
    key(&mut s, "Escape");
    click(&mut s, at(3.5, 4.0, 0.0));
    set_height(&mut s, CORNER[2] + 3.0);
    let line = &objects(&s)[0];
    assert!((0..3).all(|i| corner(line, i)[2] == CORNER[2] + 3.0));
}

#[test]
fn ground_heights_come_from_the_low_points() {
    // A bare patch around (15, 15): no points within a metre and a half.
    let points = yard().into_iter().filter(|p| ((p[0] - CORNER[0] - 15.0).powi(2) + (p[1] - CORNER[1] - 15.0).powi(2)).sqrt() > 1.5).collect();
    let mut s = open_points(points);
    // The first corner lands on top of the trunk at (5, 5).
    draw_line(&mut s, &[at(5.0, 5.0, 0.0), at(10.0, 5.0, 0.0), at(15.0, 15.0, 0.0)]);
    assert!(corner(&objects(&s)[0], 0)[2] > CORNER[2] + 1.0, "picked on the trunk");
    set_height(&mut s, CORNER[2] + 10.0);
    assert!(key_with(&mut s, "G", SHIFT));
    let line = &objects(&s)[0];
    assert_eq!([corner(line, 0)[2], corner(line, 1)[2]], [CORNER[2], CORNER[2]]);
    assert_eq!(corner(line, 2)[2], CORNER[2] + 10.0, "no points under it: it keeps its height");
    assert!(message(&s).contains("Line 1 corner 3"), "{}", message(&s));
    assert_eq!(steps(&s).last().map(String::as_str), Some("Height to ground"));

    // Nothing under any chosen corner: nothing changes.
    key(&mut s, "v");
    let bare = corner(&objects(&s)[0], 2);
    click(&mut s, bare);
    assert_eq!(draw(&s)["vertices"], 1);
    assert!(s.run("draw.z_ground", &serde_json::Value::Null).is_err());
    assert_eq!(steps(&s).len(), 3);
}

#[test]
fn flatten_to_a_plane_fits_the_selection() {
    let mut s = open();
    key(&mut s, "o");
    for p in [at(2.0, 2.0, 0.0), at(12.0, 2.0, 0.0), at(12.0, 10.0, 0.0), at(2.0, 10.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    key(&mut s, "v");
    for (p, z) in [(at(12.0, 2.0, 0.0), 1.0), (at(12.0, 10.0, 0.0), 3.0), (at(2.0, 10.0, 0.0), 5.0)] {
        click(&mut s, p);
        set_height(&mut s, CORNER[2] + z);
    }
    let z = |s: &Session| -> Vec<f64> { (0..4).map(|i| corner(&objects(s)[0], i)[2] - CORNER[2]).collect() };
    assert_eq!(z(&s), [0.0, 1.0, 3.0, 5.0]);
    key(&mut s, "Escape");
    click(&mut s, at(7.0, 2.0, 0.0));
    let flatten = widget(&panel(&s, "draw"), "Flatten to a plane").expect("a flatten button");
    press(&mut s, &flatten, None).unwrap();
    let h = z(&s);
    // On one plane over a rectangle, opposite corners sum alike; the plane keeps the mean height.
    assert!((h[0] + h[2] - h[1] - h[3]).abs() < 1e-9, "{h:?}");
    assert!((h.iter().sum::<f64>() / 4.0 - 2.25).abs() < 1e-9, "{h:?}");
    assert_eq!(steps(&s).last().map(String::as_str), Some("Flatten to a plane"));
}

#[test]
fn the_z_strip_follows_chainage_in_plan() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(8.0, 4.0, 0.0), at(8.0, 10.0, 0.0)]);
    key(&mut s, "v");
    click(&mut s, at(8.0, 4.0, 0.0));
    set_height(&mut s, CORNER[2] + 2.0);
    click(&mut s, at(8.0, 10.0, 0.0));
    set_height(&mut s, CORNER[2] + 1.0);
    let plot = widget(&panel(&s, "draw"), "Height along Line 1").expect("a Z strip");
    assert_eq!(plot["w"], "plot");
    assert_eq!(plot["series"], json!([[0.0, CORNER[2]], [6.0, CORNER[2] + 2.0], [12.0, CORNER[2] + 1.0]]));
    assert_eq!(plot["marks"], json!([0, 1, 2]));
    assert_eq!((plot["x_unit"].as_str(), plot["y_unit"].as_str()), (Some("m"), Some("m")));
}
