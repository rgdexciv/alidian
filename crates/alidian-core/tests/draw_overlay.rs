//! Drawn objects over the cloud: where their lines fall, how polygons are
//! filled, which frame they belong to, and precision far from the origin.

mod draw_common;
use alidian_core::draw::geom::cuboid_corners;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Octree};
use alidian_core::session::Session;
use draw_common::*;
use glam::{DVec3, Vec3};
use serde_json::{json, Value};

/// The triangles drawn over the main view, as places in the session's own
/// coordinates, with their colours.
fn drawn(s: &Session) -> Vec<(Vec3, [u8; 4])> {
    let eye = s.viewports()[0].camera.eye();
    s.draw_overlay(0).tris.iter().map(|v| (Vec3::from(v.pos) + eye, v.rgba)).collect()
}

fn local(s: &Session, w: [f64; 3]) -> Vec3 {
    let o = s.origin();
    Vec3::new((w[0] - o[0]) as f32, (w[1] - o[1]) as f32, (w[2] - o[2]) as f32)
}

fn bounds(points: &[Vec3]) -> (Vec3, Vec3) {
    points.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

fn lies_over(s: &Session, from: [f64; 3], to: [f64; 3]) {
    let solid: Vec<Vec3> = drawn(s).into_iter().filter(|(_, c)| c[3] == 255).map(|(p, _)| p).collect();
    assert!(!solid.is_empty(), "something is drawn");
    let (lo, hi) = bounds(&solid);
    let (a, b) = (local(s, from), local(s, to));
    for (got, want) in [(lo.x, a.x.min(b.x)), (lo.y, a.y.min(b.y)), (hi.x, a.x.max(b.x)), (hi.y, a.y.max(b.y))] {
        assert!((got - want).abs() < 0.3, "{got} vs {want}");
    }
}

#[test]
fn every_shape_draws_lines_where_it_lies() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 2.0, 0.0), at(10.0, 2.0, 0.0), at(10.0, 8.0, 0.0)]);
    lies_over(&s, at(2.0, 2.0, 0.0), at(10.0, 8.0, 0.0));

    let mut s = open();
    key(&mut s, "o");
    for p in [at(3.0, 3.0, 0.0), at(12.0, 3.0, 0.0), at(12.0, 11.0, 0.0), at(3.0, 3.0, 0.0)] {
        click(&mut s, p);
    }
    lies_over(&s, at(3.0, 3.0, 0.0), at(12.0, 11.0, 0.0));

    // A box: twelve edges and a heading tick, two triangles each.
    let mut s = open();
    key(&mut s, "b");
    for p in [at(4.0, 4.0, 0.0), at(12.0, 4.0, 0.0), at(12.0, 7.0, 0.0)] {
        click(&mut s, p);
    }
    assert_eq!(objects(&s).len(), 1, "{}", message(&s));
    assert_eq!(drawn(&s).len(), 13 * 6);
    lies_over(&s, at(4.0, 4.0, 0.0), at(12.0, 7.0, 0.0));
}

#[test]
fn concave_polygons_are_filled_by_ear_clipping() {
    let mut s = open();
    key(&mut s, "o");
    // An L: 10 by 10 with a 5 by 5 bite out of one corner, 75 square metres.
    // It starts at a corner of the bite, so a fan from the first corner
    // would cover the bite too.
    for p in [at(12.0, 7.0, 0.0), at(7.0, 7.0, 0.0), at(7.0, 12.0, 0.0), at(2.0, 12.0, 0.0), at(2.0, 2.0, 0.0), at(12.0, 2.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    let fill: Vec<Vec3> = drawn(&s).into_iter().filter(|(_, c)| c[3] < 255).map(|(p, _)| p).collect();
    assert_eq!(fill.len(), 4 * 3);
    let area: f32 = fill.chunks(3).map(|t| (t[1] - t[0]).cross(t[2] - t[0]).z.abs() / 2.0).sum();
    assert!((area - 75.0).abs() < 0.01, "{area}");
}

fn patch(x: f64) -> Octree {
    let pos = (0..500).map(|i| [x + f64::from(i % 25) * 0.4, f64::from(i / 25) * 0.4, 0.0]).collect();
    octree::build(&mut MemSource::new(pos), &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

/// A recording of three frames, with or without positions, every frame ready.
fn recording(poses: bool) -> Session {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    let positions = if poses { (0..3).map(|i| [f64::from(i) * 2.0, 0.0, 0.0]).collect() } else { Vec::new() };
    s.recording_open("drive", "KITTI drive", vec![0.0, 0.1, 0.2], positions, poses);
    for _ in 0..5 {
        s.update(W / H, H);
        let wanted = s.frames_wanted();
        if wanted.is_empty() {
            break;
        }
        for i in wanted {
            s.frame_ready(i as usize, patch(0.0));
        }
    }
    s.run("view.fit", &Value::Null).unwrap();
    s.update(W / H, H);
    s
}

fn frame(s: &Session) -> u64 {
    let f: Value = serde_json::from_str(&s.snapshot("frames")).unwrap();
    f["current"].as_u64().unwrap()
}

#[test]
fn objects_of_another_frame_are_hidden_without_poses() {
    let mut s = recording(false);
    draw_line(&mut s, &[[1.0, 1.0, 0.0], [8.0, 6.0, 0.0]]);
    assert_eq!(objects(&s)[0]["frame"], 0);
    assert!(!drawn(&s).is_empty());
    s.run("frame.next", &Value::Null).unwrap();
    s.update(W / H, H);
    assert_eq!(frame(&s), 1);
    assert!(drawn(&s).is_empty());
    s.run("frame.prev", &Value::Null).unwrap();
    s.update(W / H, H);
    assert!(!drawn(&s).is_empty());
}

#[test]
fn objects_drawn_with_poses_show_on_every_frame() {
    let mut s = recording(true);
    draw_line(&mut s, &[[1.0, 1.0, 0.0], [8.0, 6.0, 0.0]]);
    assert!(objects(&s)[0]["frame"].is_null());
    s.run("frame.next", &Value::Null).unwrap();
    s.update(W / H, H);
    assert_eq!(frame(&s), 1);
    assert!(!drawn(&s).is_empty());
}

#[test]
fn huge_coordinates_draw_without_jitter() {
    let mut s = open();
    key(&mut s, "b");
    for p in [at(4.0, 4.0, 0.0), at(12.0, 4.0, 0.0), at(12.0, 7.0, 0.0)] {
        click(&mut s, p);
    }
    let id = objects(&s)[0]["id"].clone();
    // A box whose middle is at millimetres in survey coordinates.
    let middle = [CORNER[0] + 8.123, CORNER[1] + 5.456, CORNER[2] + 1.789];
    s.run("draw.update", &json!({ "id": id, "cx": middle[0], "cy": middle[1], "cz": middle[2], "size_x": 6.0, "size_y": 2.0, "size_z": 1.0, "yaw": 0.0 })).unwrap();
    let tris = drawn(&s);
    // Each edge is two triangles; the two ends of its first side meet at a corner.
    let ends: Vec<Vec3> = tris.chunks(6).map(|t| (t[0].0 + t[1].0) / 2.0).collect();
    for c in cuboid_corners(DVec3::from(middle), DVec3::new(6.0, 2.0, 1.0), 0.0) {
        let want = local(&s, c.to_array());
        assert!(ends.iter().any(|e| (*e - want).length() < 1e-3), "corner {want} not drawn within a millimetre");
    }
}
