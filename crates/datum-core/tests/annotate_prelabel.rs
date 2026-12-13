//! Proposals from the cloud's shape: ground, clusters, fitted boxes.

use datum_core::annotate::prelabel::{GeometricProposer, Proposer};
use datum_core::annotate::Taxonomy;
use datum_core::draw::Shape;
use glam::DVec3;

/// Ground 40 by 40 m, rising gently, a point every 25 cm.
fn ground() -> Vec<DVec3> {
    let mut out = Vec::new();
    for i in 0..160 {
        for j in 0..160 {
            let (x, y) = (f64::from(i) * 0.25 - 20.0, f64::from(j) * 0.25 - 20.0);
            out.push(DVec3::new(x, y, 0.02 * x));
        }
    }
    out
}

/// A solid block of points standing on that ground, turned by `yaw` degrees.
fn block(center: [f64; 2], size: [f64; 3], yaw: f64, step: f64) -> Vec<DVec3> {
    let (s, c) = yaw.to_radians().sin_cos();
    let floor = 0.02 * center[0];
    let mut out = Vec::new();
    let n = |v: f64| (v / step).round() as i32;
    for a in 0..=n(size[0]) {
        for b in 0..=n(size[1]) {
            for h in 1..=n(size[2]) {
                let (u, v) = (f64::from(a) * step - size[0] / 2.0, f64::from(b) * step - size[1] / 2.0);
                // Only the outside of the block, as a scanner sees it.
                let edge = a == 0 || a == n(size[0]) || b == 0 || b == n(size[1]) || h == n(size[2]);
                if edge {
                    out.push(DVec3::new(center[0] + u * c - v * s, center[1] + u * s + v * c, floor + f64::from(h) * step));
                }
            }
        }
    }
    out
}

fn boxes(points: &[DVec3]) -> Vec<(Option<String>, [f64; 3], [f64; 3], f64)> {
    let t = Taxonomy::driving();
    let mut out: Vec<_> = GeometricProposer::default()
        .propose(points, &t)
        .into_iter()
        .filter_map(|p| match p.shape {
            Shape::Cuboid { center, size, yaw } => Some((p.class, center, size, yaw)),
            _ => None,
        })
        .collect();
    out.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
    out
}

/// Headings of a box are the same whichever end is the front.
fn axis_apart(a: f64, b_deg: f64) -> f64 {
    let d = (a.to_degrees() - b_deg).rem_euclid(180.0);
    d.min(180.0 - d)
}

#[test]
fn ground_and_two_cars_give_two_proposals() {
    let mut points = ground();
    points.extend(block([-8.0, 3.0], [4.5, 1.8, 1.5], 0.0, 0.1));
    points.extend(block([6.0, -5.0], [4.5, 1.8, 1.5], 30.0, 0.1));
    let found = boxes(&points);
    assert_eq!(found.len(), 2, "{found:?}");
    for ((class, center, size, yaw), (x, y, heading)) in found.iter().zip([(-8.0, 3.0, 0.0), (6.0, -5.0, 30.0)]) {
        assert_eq!(class.as_deref(), Some("car"));
        assert!((center[0] - x).abs() < 0.3 && (center[1] - y).abs() < 0.3, "{center:?}");
        assert!((size[0] - 4.5).abs() < 0.35 && (size[1] - 1.8).abs() < 0.35 && (size[2] - 1.5).abs() < 0.3, "{size:?}");
        assert!(axis_apart(*yaw, heading) < 5.0, "{}", yaw.to_degrees());
        // The box stands on the ground.
        assert!((center[2] - size[2] / 2.0 - 0.02 * x).abs() < 0.2, "{center:?} {size:?}");
    }
}

#[test]
fn a_flat_scene_gives_none() {
    assert!(boxes(&ground()).is_empty());
    assert!(boxes(&[]).is_empty());
}

#[test]
fn class_comes_from_the_size_range() {
    let mut points = ground();
    points.extend(block([0.0, 0.0], [0.6, 0.5, 1.7], 0.0, 0.05));
    points.extend(block([10.0, 0.0], [4.2, 1.9, 1.6], 0.0, 0.1));
    points.extend(block([-10.0, -10.0], [3.0, 3.0, 0.6], 0.0, 0.1));
    let found = boxes(&points);
    let classes: Vec<Option<&str>> = found.iter().map(|f| f.0.as_deref()).collect();
    // A crate fits no label: proposed, with no class guessed.
    assert_eq!(classes, [None, Some("pedestrian"), Some("car")]);
}
