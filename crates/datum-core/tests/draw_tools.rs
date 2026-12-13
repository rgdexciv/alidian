use datum_core::draw::tools::{finish, ToolKind};
use datum_core::draw::Shape;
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
        assert!(!kind.hint(0).is_empty() && !kind.title().is_empty() && kind.command().starts_with("draw."));
    }
    assert_eq!(ToolKind::Cuboid.takes(), Some(3));
    assert_eq!(ToolKind::Polyline.takes(), None);
}
