//! Proposals from the cloud's shape: ground, clusters, fitted boxes.

use alidian_core::annotate::prelabel::{GeometricProposer, Proposer};
use alidian_core::annotate::Taxonomy;
use alidian_core::draw::Shape;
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

/// A proposal as its label, middle, size and heading.
type Found = (Option<String>, [f64; 3], [f64; 3], f64);

fn boxes(points: &[DVec3]) -> Vec<Found> {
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

// --- proposals in the session ---------------------------------------------------------

mod draw_common;
use alidian_core::session::Session;
use draw_common::{at, ctrl, objects, open_points, steps, CORNER, H, W};
use serde_json::{json, Value};

/// Ground 40 by 40 m at survey coordinates, and cars standing on it at `cars` (corner-relative).
fn street(cars: &[[f64; 2]]) -> Session {
    let mut points: Vec<[f64; 3]> = Vec::new();
    for i in 0..160 {
        for j in 0..160 {
            points.push(at(f64::from(i) * 0.25, f64::from(j) * 0.25, 0.0));
        }
    }
    for c in cars {
        for p in block([c[0], c[1]], [4.5, 1.8, 1.5], 0.0, 0.1) {
            // The block stands on a slope of 2%; here the ground is flat.
            points.push(at(p.x, p.y, p.z - 0.02 * c[0]));
        }
    }
    open_points(points)
}

fn proposals(s: &Session) -> Vec<Value> {
    let labels: Value = serde_json::from_str(&s.snapshot("labels")).unwrap();
    labels["proposals"].as_array().cloned().unwrap_or_default()
}

fn message(s: &Session) -> String {
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    status["message"].as_str().unwrap_or("").to_string()
}

#[test]
fn accepting_makes_objects_in_one_step() {
    let mut s = street(&[[10.0, 10.0], [25.0, 28.0]]);
    s.run("prelabel.run", &Value::Null).unwrap();
    assert_eq!(proposals(&s).len(), 2, "{}", message(&s));
    assert!(proposals(&s).iter().all(|p| p["class"] == "car"));
    s.run("prelabel.accept_all", &Value::Null).unwrap();
    let made = objects(&s);
    assert_eq!(made.len(), 2);
    assert!(made.iter().all(|o| o["label"] == "car" && o["attrs"]["occluded"] == "None"));
    assert_eq!(steps(&s), ["Accept proposals"]);
    assert!(proposals(&s).is_empty());
    ctrl(&mut s, "z");
    assert!(objects(&s).is_empty());
}

#[test]
fn rejected_proposals_leave_nothing() {
    let mut s = street(&[[10.0, 10.0], [25.0, 28.0]]);
    s.run("prelabel.run", &Value::Null).unwrap();
    s.run("prelabel.reject", &json!({ "i": 0 })).unwrap();
    assert_eq!(proposals(&s).len(), 1);
    s.run("prelabel.accept", &json!({ "i": 0 })).unwrap();
    assert_eq!((objects(&s).len(), steps(&s)), (1, vec!["Accept proposal".to_string()]));
    s.run("prelabel.run", &Value::Null).unwrap();
    s.run("prelabel.reject_all", &Value::Null).unwrap();
    assert!(proposals(&s).is_empty());
    assert_eq!(objects(&s).len(), 1);
}

#[test]
fn a_flat_scene_gives_none_and_says_so() {
    let mut s = street(&[]);
    s.run("prelabel.run", &Value::Null).unwrap();
    assert!(proposals(&s).is_empty());
    assert!(message(&s).contains("No proposals"), "{}", message(&s));
}

#[test]
fn a_run_takes_the_points_in_view() {
    let mut s = street(&[[6.0, 6.0], [34.0, 34.0]]);
    // Close in on the first car: the second leaves the view.
    s.camera.target = glam::Vec3::new((CORNER[0] + 6.0 - s.origin()[0]) as f32, (CORNER[1] + 6.0 - s.origin()[1]) as f32, 0.0);
    s.camera.dist = 8.0;
    s.update(W / H, H);
    s.run("prelabel.run", &Value::Null).unwrap();
    let found = proposals(&s);
    assert_eq!(found.len(), 1, "{}", message(&s));
    assert!((found[0]["shape"]["center"][0].as_f64().unwrap() - (CORNER[0] + 6.0)).abs() < 0.5);
}

#[test]
fn proposals_are_drawn_and_listed() {
    let mut s = street(&[[10.0, 10.0]]);
    s.run("prelabel.run", &Value::Null).unwrap();
    assert!(!s.draw_overlay(0).tris.is_empty(), "a proposal is drawn");
    let panel = serde_json::to_value(s.panels()).unwrap();
    let labels = panel.as_array().unwrap().iter().find(|p| p["id"] == "labels").unwrap().to_string();
    assert!(labels.contains("Proposals (1)") && labels.contains("prelabel.accept_all"), "{labels}");
}
