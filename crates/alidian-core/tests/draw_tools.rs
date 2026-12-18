use alidian_core::draw::tools::{finish, ToolKind};
use alidian_core::draw::Shape;
use glam::DVec3;

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn no_points(_: &[DVec3; 4]) -> Option<(f64, f64)> {
    None
}

#[test]
fn clicks_make_a_polyline() {
    let shape = finish(ToolKind::Polyline, &[v(0.0, 0.0, 1.0), v(5.0, 0.0, 1.0), v(5.0, 5.0, 2.0)], 0.05, &no_points).unwrap();
    assert_eq!(shape, Shape::Polyline { points: vec![[0.0, 0.0, 1.0], [5.0, 0.0, 1.0], [5.0, 5.0, 2.0]] });
}

#[test]
fn repeated_and_collinear_vertices_are_refused_with_a_reason() {
    let one = finish(ToolKind::Polyline, &[v(1.0, 1.0, 0.0), v(1.0, 1.0, 0.0)], 0.05, &no_points).unwrap_err();
    assert!(one.contains("two"), "{one}");
    let flat = finish(ToolKind::Polygon, &[v(0.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(2.0, 2.0, 0.0)], 0.05, &no_points).unwrap_err();
    assert!(flat.contains("line"), "{flat}");
    let bow = finish(ToolKind::Polygon, &[v(0.0, 0.0, 0.0), v(4.0, 4.0, 0.0), v(4.0, 0.0, 0.0), v(0.0, 4.0, 0.0)], 0.05, &no_points).unwrap_err();
    assert!(bow.contains("crosses itself"), "{bow}");
}

#[test]
fn a_polygon_closed_on_its_first_vertex_keeps_one_copy_of_it() {
    let shape = finish(ToolKind::Polygon, &[v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 3.0, 0.0), v(0.0, 0.0, 0.0)], 0.05, &no_points).unwrap();
    assert_eq!(shape.points().len(), 3);
}

#[test]
fn three_clicks_make_a_box_with_the_heading_of_its_first_side() {
    let span = |_: &[DVec3; 4]| Some((10.0, 11.8));
    let Shape::Cuboid { center, size, yaw } = finish(ToolKind::Cuboid, &[v(0.0, 0.0, 10.0), v(0.0, 4.0, 10.0), v(-2.0, 1.0, 10.0)], 0.05, &span).unwrap() else {
        panic!("a box")
    };
    assert!((yaw.to_degrees() - 90.0).abs() < 1e-9, "heading north");
    assert!((size[0] - 4.0).abs() < 1e-9 && (size[1] - 2.0).abs() < 1e-9, "length 4 along the first side, width 2 out to the third click");
    assert!((size[2] - 1.8).abs() < 1e-9 && (center[2] - 10.9).abs() < 1e-9, "height from the points inside");
    assert!((center[0] + 1.0).abs() < 1e-9 && (center[1] - 2.0).abs() < 1e-9);

    let Shape::Cuboid { size, .. } = finish(ToolKind::Cuboid, &[v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 2.0, 0.0)], 0.05, &no_points).unwrap() else {
        panic!("a box")
    };
    assert_eq!(size[2], 1.5, "no points inside: a man's height");
    let thin = finish(ToolKind::Cuboid, &[v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(6.0, 0.0, 0.0)], 0.05, &no_points).unwrap_err();
    assert!(thin.contains("width"), "{thin}");
}

#[test]
fn arcs_and_curves_become_lines() {
    let arc = finish(ToolKind::Arc, &[v(10.0, 0.0, 0.0), v(0.0, 10.0, 0.0), v(-10.0, 0.0, 0.0)], 0.05, &no_points).unwrap();
    assert!(matches!(arc, Shape::Polyline { ref points } if points.len() > 10));
    let curve = finish(ToolKind::Spline, &[v(0.0, 0.0, 0.0), v(10.0, 5.0, 0.0), v(20.0, 0.0, 0.0)], 0.05, &no_points).unwrap();
    assert!(matches!(curve, Shape::Polyline { ref points } if points.len() > 3));
}

#[test]
fn every_tool_says_what_to_do_next() {
    for kind in ToolKind::ALL {
        // Drawing tools run draw.* commands; painting tools seg.* ones.
        let area = if kind.paints() { "seg." } else { "draw." };
        assert!(!kind.hint(0).is_empty() && !kind.title().is_empty() && kind.command().starts_with(area), "{kind:?}");
    }
    assert_eq!(ToolKind::ALL.len(), ToolKind::DRAW.len() + ToolKind::PAINT.len());
    assert_eq!(ToolKind::Cuboid.takes(), Some(3));
    assert_eq!(ToolKind::Polyline.takes(), None);
}

// --- in the view -------------------------------------------------------------

mod draw_common;
use draw_common::*;

#[test]
fn clicks_make_a_polyline_and_enter_finishes() {
    let mut s = open();
    assert!(key(&mut s, "l"));
    assert_eq!(draw(&s)["tool"], "Line");
    for p in [at(2.0, 2.0, 0.0), at(10.0, 2.0, 0.0), at(10.0, 8.0, 0.0)] {
        click(&mut s, p);
    }
    assert_eq!(draw(&s)["draft"], 3);
    key(&mut s, "Enter");
    let all = objects(&s);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0]["kind"].as_str(), all[0]["corners"].as_u64()), (Some("line"), Some(3)));
    assert!(near(corner(&all[0], 0), at(2.0, 2.0, 0.0), 1e-3));
    assert!(near(corner(&all[0], 2), at(10.0, 8.0, 0.0), 1e-3));
    assert_eq!(steps(&s), ["Draw line"]);
    assert_eq!(draw(&s)["selected"][0], all[0]["id"]);
    // The tool stays in hand for the next line.
    assert_eq!((draw(&s)["tool"].as_str(), draw(&s)["draft"].as_u64()), (Some("Line"), Some(0)));
}

#[test]
fn a_double_click_finishes_a_line() {
    let mut s = open();
    key(&mut s, "l");
    click(&mut s, at(2.0, 2.0, 0.0));
    double_click(&mut s, at(9.0, 3.0, 0.0));
    let all = objects(&s);
    assert_eq!(all.len(), 1);
    assert_eq!(all[0]["corners"], 2);
}

#[test]
fn a_polygon_closes_on_its_first_vertex() {
    let mut s = open();
    key(&mut s, "o");
    for p in [at(2.0, 2.0, 0.0), at(12.0, 2.0, 0.0), at(12.0, 9.0, 0.0), at(4.0, 11.0, 0.0), at(2.0, 2.0, 0.0)] {
        click(&mut s, p);
    }
    let all = objects(&s);
    assert_eq!(all.len(), 1);
    assert_eq!((all[0]["kind"].as_str(), all[0]["corners"].as_u64()), (Some("polygon"), Some(4)));
    assert!((all[0]["area"].as_f64().unwrap() - 73.0).abs() < 1e-3);
    assert_eq!(steps(&s), ["Draw polygon"]);
}

#[test]
fn corners_on_one_line_are_refused_in_the_view_with_a_reason() {
    let mut s = open();
    key(&mut s, "o");
    for p in [at(2.0, 2.0, 0.0), at(6.0, 2.0, 0.0), at(10.0, 2.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    assert!(objects(&s).is_empty());
    assert!(message(&s).contains("line"), "{}", message(&s));
    // The corners stay, so another can be added.
    assert_eq!(draw(&s)["draft"], 3);
}

#[test]
fn backspace_and_escape_behave_as_in_measuring() {
    let mut s = open();
    key(&mut s, "l");
    click(&mut s, at(2.0, 2.0, 0.0));
    click(&mut s, at(8.0, 2.0, 0.0));
    key(&mut s, "Backspace");
    assert_eq!(draw(&s)["draft"], 1);
    key(&mut s, "Escape");
    assert_eq!((draw(&s)["draft"].as_u64(), draw(&s)["tool"].as_str()), (Some(0), Some("Line")));
    key(&mut s, "Escape");
    assert!(draw(&s)["tool"].is_null());
}

#[test]
fn dragging_still_turns_the_view_while_drawing() {
    let mut s = open();
    key(&mut s, "l");
    let before = s.camera.yaw;
    drag(&mut s, (W * 0.5, H * 0.5), (W * 0.5 + 200.0, H * 0.5));
    assert!((s.camera.yaw - before).abs() > 0.1);
    assert_eq!(draw(&s)["draft"], 0);
}

#[test]
fn drawing_and_measuring_tools_put_each_other_down() {
    let mut s = open();
    key(&mut s, "l");
    key(&mut s, "d");
    let measure: serde_json::Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    assert_eq!((draw(&s)["tool"].is_null(), measure["tool"].as_str()), (true, Some("measure.distance")));
    key(&mut s, "o");
    let measure: serde_json::Value = serde_json::from_str(&s.snapshot("measure")).unwrap();
    assert_eq!((draw(&s)["tool"].as_str(), measure["tool"].as_str()), (Some("Polygon"), Some("select")));
}

#[test]
fn the_toolbar_holds_the_drawing_tools_with_their_keys() {
    let mut s = open();
    key(&mut s, "o");
    let bar = serde_json::to_value(s.toolbar()).unwrap();
    let group = bar.as_array().unwrap().iter().find(|g| g["label"] == "Draw").cloned().expect("a Draw group");
    let tools = group["tools"].as_array().unwrap();
    let glyphs: Vec<&str> = tools.iter().map(|t| t["glyph"].as_str().unwrap()).collect();
    assert_eq!(glyphs, ["polyline", "polygon", "cuboid", "arc", "spline", "vertex", "cut"]);
    assert!(tools.iter().all(|t| !t["d"].as_str().unwrap().is_empty()));
    let pressed: Vec<bool> = tools.iter().map(|t| t["pressed"].as_bool().unwrap()).collect();
    assert_eq!(pressed, [false, true, false, false, false, false, false]);
    assert_eq!(tools[0]["keys"][0], "L");
}

#[test]
fn the_draw_panel_says_what_to_do_next_and_holds_the_snapping() {
    let mut s = open();
    key(&mut s, "l");
    click(&mut s, at(2.0, 2.0, 0.0));
    let p = panel(&s, "draw");
    assert!(widget(&p, "Click the next point.").is_some());
    let corners = widget(&p, "Corners").expect("a corner snapping switch");
    assert_eq!(corners["on"], true);
    press(&mut s, &corners, None).unwrap();
    assert!(!s.settings().draw.vertex);
    let reach = widget(&panel(&s, "draw"), "Snap reach").expect("a reach slider");
    press(&mut s, &reach, Some(serde_json::json!(16))).unwrap();
    assert_eq!(s.settings().draw.tolerance_px, 16.0);
}
