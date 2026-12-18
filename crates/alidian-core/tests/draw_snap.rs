use alidian_core::draw::snap::{nearest_on_segment, to_angle, to_grid};
use glam::{DVec2, DVec3};

#[test]
fn grid_rounds_to_the_shown_spacing() {
    assert_eq!(to_grid(DVec3::new(12.34, -7.6, 3.21), 0.5), DVec3::new(12.5, -7.5, 3.21), "height is left alone");
    assert_eq!(to_grid(DVec3::new(512_003.7, 4_180_001.2, 0.0), 10.0), DVec3::new(512_000.0, 4_180_000.0, 0.0));
    assert_eq!(to_grid(DVec3::new(1.26, 0.0, 0.0), 0.0), DVec3::new(1.26, 0.0, 0.0), "no spacing, no rounding");
}

#[test]
fn angle_snaps_direction_to_fifteen_degrees() {
    let from = DVec3::new(0.0, 0.0, 2.0);
    // 10 m out at 37 degrees: turned to 30, same length in plan, height kept.
    let to = DVec3::new(10.0 * 37f64.to_radians().cos(), 10.0 * 37f64.to_radians().sin(), 5.0);
    let snapped = to_angle(from, to, 15.0);
    let dir = (snapped - from).truncate();
    assert!((dir.y.atan2(dir.x).to_degrees() - 30.0).abs() < 1e-9);
    assert!((dir.length() - 10.0).abs() < 1e-9);
    assert_eq!(snapped.z, 5.0);
    assert_eq!(to_angle(from, from, 15.0), from, "no direction, nothing to turn");
}

#[test]
fn nearest_point_on_a_segment() {
    let (a, b) = (DVec2::new(0.0, 0.0), DVec2::new(10.0, 0.0));
    assert_eq!(nearest_on_segment(DVec2::new(4.0, 3.0), a, b), (0.4, DVec2::new(4.0, 0.0)));
    assert_eq!(nearest_on_segment(DVec2::new(-5.0, 1.0), a, b), (0.0, a));
    assert_eq!(nearest_on_segment(DVec2::new(3.0, 3.0), a, a), (0.0, a), "a segment of no length is its end");
}

// --- in the view -------------------------------------------------------------

mod draw_common;
use alidian_core::draw::{Snap, SnapKind};
use alidian_core::session::Session;
use draw_common::*;
use serde_json::json;

fn snap_at(s: &Session, world: [f64; 3], dx: f32, from: Option<[f64; 3]>) -> Option<Snap> {
    let (x, y) = on_screen(s, world);
    s.snap(0, x + dx, y, from.map(DVec3::from))
}

#[test]
fn vertex_beats_edge_beats_cloud() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 2.0, 0.0), at(10.0, 2.0, 0.0)]);
    let end = snap_at(&s, at(10.0, 2.0, 0.0), 4.0, None).unwrap();
    assert_eq!(end.kind, SnapKind::Vertex);
    assert!(near(end.point.to_array(), at(10.0, 2.0, 0.0), 1e-9));
    let on_line = snap_at(&s, at(3.5, 2.0, 0.0), 0.0, None).unwrap();
    assert_eq!(on_line.kind, SnapKind::Edge);
    assert!((on_line.point.y - at(0.0, 2.0, 0.0)[1]).abs() < 1e-6);
    let ground = snap_at(&s, at(15.0, 15.0, 0.0), 0.0, None).unwrap();
    assert_eq!(ground.kind, SnapKind::Cloud);
    assert!(near(ground.point.to_array(), at(15.0, 15.0, 0.0), 1e-3));
}

#[test]
fn midpoint_of_a_segment_is_found() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 2.0, 0.0), at(10.0, 6.0, 0.0)]);
    let mid = snap_at(&s, at(6.0, 4.0, 0.0), 3.0, None).unwrap();
    assert_eq!(mid.kind, SnapKind::Midpoint);
    assert!(near(mid.point.to_array(), at(6.0, 4.0, 0.0), 1e-9));
}

#[test]
fn empty_space_falls_back_to_the_working_plane() {
    let mut s = open();
    s.run("snap.set", &json!({ "kind": "cloud", "on": false })).unwrap();
    let from = at(5.0, 5.0, 3.0);
    let level = snap_at(&s, at(15.0, 12.0, 0.0), 0.0, Some(from)).unwrap();
    assert_eq!(level.kind, SnapKind::Plane);
    assert!((level.point.z - from[2]).abs() < 1e-3);
    // With nothing placed yet, the plane is the ground under the pointer.
    let first = snap_at(&s, at(15.0, 12.0, 0.0), 0.0, None).unwrap();
    assert!((first.point.z - CORNER[2]).abs() < 1e-3);
}

#[test]
fn a_ray_along_the_plane_gives_no_point() {
    let mut s = open();
    s.run("snap.set", &json!({ "kind": "cloud", "on": false })).unwrap();
    s.camera.pitch = 0.0;
    s.update(W / H, H);
    assert!(s.snap(0, W * 0.5, 2.0, None).is_none());
    for y in [2.0, H * 0.25, H * 0.5, H * 0.75, H - 2.0] {
        if let Some(snap) = s.snap(0, W * 0.5, y, None) {
            assert!(snap.point.is_finite());
        }
    }
    // A click there says why nothing was placed.
    key(&mut s, "l");
    click_xy(&mut s, (W * 0.5, 2.0), 0);
    assert_eq!(draw(&s)["draft"], 0);
    assert!(!message(&s).is_empty());
}

#[test]
fn ground_is_the_low_points_under_the_cursor() {
    let s = open();
    let trunk = s.ground_at(DVec2::new(CORNER[0] + 5.0, CORNER[1] + 5.0)).unwrap();
    assert!((trunk - CORNER[2]).abs() < 0.05, "{trunk}");
    assert_eq!(s.ground_at(DVec2::new(CORNER[0] + 900.0, CORNER[1])), None);
}

#[test]
fn snapping_can_be_turned_off_and_its_reach_changed() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 2.0, 0.0), at(10.0, 2.0, 0.0)]);
    assert!(key(&mut s, "s"));
    assert_eq!(draw(&s)["settings"]["snap"], false);
    assert_eq!(snap_at(&s, at(10.0, 2.0, 0.0), 4.0, None).unwrap().kind, SnapKind::Plane);
    key(&mut s, "s");
    s.run("snap.tolerance", &json!({ "px": 3 })).unwrap();
    assert_ne!(snap_at(&s, at(10.0, 2.0, 0.0), 4.0, None).unwrap().kind, SnapKind::Vertex);
    assert_eq!(s.settings().draw.tolerance_px, 3.0);
}

#[test]
fn an_edge_snap_lands_under_the_pointer_in_perspective() {
    let mut s = open();
    draw_line(&mut s, &[at(8.0, 16.0, 0.0), at(18.0, 16.0, 0.0)]);
    // A slanting view: the line's far end looks shorter than its near end.
    s.camera.pitch = 0.45;
    s.update(W / H, H);
    for x in [9.5, 11.0, 14.5, 16.5] {
        let snap = snap_at(&s, at(x, 16.0, 0.0), 0.0, None).unwrap();
        assert_eq!(snap.kind, SnapKind::Edge);
        assert!(near(snap.point.to_array(), at(x, 16.0, 0.0), 1e-3), "{x}: {:?}", snap.point - DVec3::from(at(x, 16.0, 0.0)));
    }
}
