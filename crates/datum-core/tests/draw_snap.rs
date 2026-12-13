use datum_core::draw::snap::{nearest_on_segment, to_angle, to_grid};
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
