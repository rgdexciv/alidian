//! Snapping: the places a click is pulled to, and the rules for each.

use glam::{DVec2, DVec3};

/// A place in plan rounded to the nearest grid crossing; height kept.
pub fn to_grid(p: DVec3, spacing: f64) -> DVec3 {
    if !(spacing.is_finite() && spacing > 0.0) {
        return p;
    }
    DVec3::new((p.x / spacing).round() * spacing, (p.y / spacing).round() * spacing, p.z)
}

/// `to` turned about `from` in plan so the direction between them is a
/// multiple of `step_degrees`; the length in plan and the height of `to` kept.
pub fn to_angle(from: DVec3, to: DVec3, step_degrees: f64) -> DVec3 {
    let d = (to - from).truncate();
    let len = d.length();
    if len <= 1e-12 || !(step_degrees.is_finite() && step_degrees > 0.0) {
        return to;
    }
    let step = step_degrees.to_radians();
    let angle = (d.y.atan2(d.x) / step).round() * step;
    DVec3::new(from.x + len * angle.cos(), from.y + len * angle.sin(), to.z)
}

/// The share of the way from `a` to `b` of the point nearest `p`, and that point.
pub fn nearest_on_segment(p: DVec2, a: DVec2, b: DVec2) -> (f64, DVec2) {
    let d = b - a;
    if d.length_squared() <= 0.0 {
        return (0.0, a);
    }
    let t = ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0);
    (t, a + d * t)
}
