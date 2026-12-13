//! Operations on drawn shapes that make new ones: joining lines end to end
//! and joining polygons into one.

use glam::{DVec2, DVec3};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;

/// Join two lines at their nearest ends, turning either round as needed.
/// Ends further apart in plan than `tolerance` are refused; ends a little
/// apart are joined by a short segment.
pub fn merge_lines(a: &[DVec3], b: &[DVec3], tolerance: f64) -> Result<Vec<DVec3>, String> {
    let (Some(&a0), Some(&a1), Some(&b0), Some(&b1)) = (a.first(), a.last(), b.first(), b.last()) else {
        return Err("Both lines need points to be joined.".into());
    };
    let gap = |p: DVec3, q: DVec3| (p.truncate() - q.truncate()).length();
    // Which end of each meets: the end of `a` with the start of `b`, and so on.
    let options = [(gap(a1, b0), false, false), (gap(a1, b1), false, true), (gap(a0, b0), true, false), (gap(a0, b1), true, true)];
    let (distance, flip_a, flip_b) = options.into_iter().fold(options[0], |best, o| if o.0 < best.0 { o } else { best });
    if distance > tolerance {
        return Err(format!("These lines' nearest ends are {distance:.2} m apart. Lines join where their ends meet."));
    }
    let mut first: Vec<DVec3> = a.to_vec();
    let mut second: Vec<DVec3> = b.to_vec();
    if flip_a {
        first.reverse();
    }
    if flip_b {
        second.reverse();
    }
    if let (Some(end), Some(start)) = (first.last(), second.first()) {
        if (*end - *start).length() <= 1e-9 {
            second.remove(0);
        }
    }
    first.extend(second);
    Ok(first)
}

/// The height where a place in plan lies on the nearest of the outlines.
fn height_at(p: DVec2, outlines: &[Vec<DVec3>]) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    for outline in outlines {
        let n = outline.len();
        for i in 0..n {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            let d = (b - a).truncate();
            let t = if d.length_squared() > 0.0 { ((p - a.truncate()).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            let on = a + (b - a) * t;
            let gap = (on.truncate() - p).length();
            if gap < best.0 {
                best = (gap, on.z);
            }
        }
    }
    best.1
}

/// Join polygons that overlap or touch into one outline. Refused when they
/// make more than one piece, or a piece with a hole.
pub fn union(polygons: &[Vec<DVec3>]) -> Result<Vec<DVec3>, String> {
    let plan = |p: &Vec<DVec3>| -> Vec<[f64; 2]> {
        let mut ring: Vec<[f64; 2]> = p.iter().map(|q| [q.x, q.y]).collect();
        // Every outline anticlockwise, so overlaps add up rather than cancel.
        let twice: f64 = (0..ring.len()).map(|i| ring[i][0] * ring[(i + 1) % ring.len()][1] - ring[(i + 1) % ring.len()][0] * ring[i][1]).sum();
        if twice < 0.0 {
            ring.reverse();
        }
        ring
    };
    let Some((first, rest)) = polygons.split_first() else {
        return Err("There are no polygons to join.".into());
    };
    if polygons.iter().any(|p| p.len() < 3 || p.iter().any(|q| !q.is_finite())) {
        return Err("Every polygon to join needs three corners.".into());
    }
    let subject = vec![plan(first)];
    let clip: Vec<Vec<[f64; 2]>> = rest.iter().map(plan).collect();
    let shapes = subject.overlay(&clip, OverlayRule::Union, FillRule::NonZero);
    match shapes.as_slice() {
        [shape] => match shape.as_slice() {
            [outline] => Ok(outline.iter().map(|q| DVec3::new(q[0], q[1], height_at(DVec2::new(q[0], q[1]), polygons))).collect()),
            [] => Err("Joining these polygons left nothing.".into()),
            _ => Err("Joined, these polygons would enclose a hole, which a polygon here cannot hold.".into()),
        },
        [] => Err("Joining these polygons left nothing.".into()),
        _ => Err("These polygons do not touch, so they cannot be joined into one.".into()),
    }
}
