//! Heavy paths on data the size of real scans: Follow on a full sweep,
//! ground-aware painting on dense points, and long brush and lasso strokes.
//! Each must finish within a tick a person would accept, even in this
//! unoptimised test build.

mod draw_common;
use alidian_core::io::MemSource;
use alidian_core::keymap::{ALT, SHIFT};
use alidian_core::nav::PointerKind;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use draw_common::{at, key, key_with, open_points, pointer, H, W};
use serde_json::{json, Value};
use std::time::Instant;

/// About 20,000 ground points a quarter metre apart, and a car's shell with its middle at x = `car_x`.
fn sweep(car_x: f64) -> Vec<[f64; 3]> {
    let mut out = Vec::new();
    for i in -70..70 {
        for j in -70..70 {
            out.push([f64::from(i) * 0.25, f64::from(j) * 0.25, 0.0]);
        }
    }
    for a in 0..=40 {
        for b in 0..=20 {
            for h in 1..=15 {
                if a == 0 || a == 40 || b == 0 || b == 20 || h == 15 {
                    out.push([car_x + f64::from(a) * 0.1 - 2.0, f64::from(b) * 0.1 - 1.0, f64::from(h) * 0.1]);
                }
            }
        }
    }
    out
}

/// Answer every frame and part the session asks for; the slowest tick, in seconds.
fn serve(s: &mut Session, frames: &[Built]) -> f64 {
    let mut slowest = 0.0f64;
    for _ in 0..60 {
        s.update(W / H, H);
        let wanted = s.frames_wanted();
        for &i in &wanted {
            s.frame_ready(i as usize, frames[i as usize].tree.clone());
        }
        let nodes = s.node_wanted();
        for &(scene, node) in &nodes {
            let f = (0..frames.len()).find(|f| s.frame_scene(*f) == Some(scene)).unwrap_or(0);
            s.node_load(scene, node, frames[f].chunks[node as usize].clone());
        }
        let t = Instant::now();
        s.advance(16.0);
        slowest = slowest.max(t.elapsed().as_secs_f64());
        if wanted.is_empty() && nodes.is_empty() && !s.following() {
            break;
        }
    }
    slowest
}

#[test]
fn follow_keeps_the_tab_responsive_on_a_full_sweep() {
    let frames: Vec<Built> = (0..2).map(|f| octree::build(&mut MemSource::new(sweep(4.0 + f as f64)), &BuildOpts::default(), &mut |_| {}).unwrap()).collect();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s.recording_open("drive", "KITTI raw", vec![0.0, 0.1], vec![[0.0; 3]; 2], true);
    serve(&mut s, &frames);
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    s.run("draw.cuboid", &Value::Null).unwrap();
    s.place_box([4.0, 0.0, 0.75], [4.0, 2.0, 1.5], 0.0).unwrap();
    s.run("track.follow", &json!({ "frames": 1 })).unwrap();
    let slowest = serve(&mut s, &frames);
    let car: Value = serde_json::from_str::<Value>(&s.snapshot("draw")).unwrap()["objects"][0].clone();
    let keys: Vec<&String> = car["track"]["keys"].as_object().unwrap().keys().collect();
    assert_eq!(keys, ["0", "1"], "followed onto the next frame");
    let x = car["track"]["keys"]["1"]["center"][0].as_f64().unwrap();
    assert!((x - 5.0).abs() < 0.3, "on the car, at {x}");
    assert!(slowest < 1.0, "a tick of Follow took {slowest:.2} s");
}

fn grid(n: u32, step: f64) -> Vec<[f64; 3]> {
    (0..n).flat_map(|y| (0..n).map(move |x| at(f64::from(x) * step, f64::from(y) * step, 0.0))).collect()
}

/// Press, move along the path, and release; seconds the release took.
fn stroke(s: &mut Session, path: &[(f32, f32)]) -> f64 {
    pointer(s, PointerKind::Down, path[0], 0);
    for p in &path[1..] {
        pointer(s, PointerKind::Move, *p, 0);
    }
    let t = Instant::now();
    pointer(s, PointerKind::Up, *path.last().unwrap(), 0);
    t.elapsed().as_secs_f64()
}

fn painted(s: &Session, total: u32) -> usize {
    let scene = s.scenes().next().unwrap().0;
    (0..total).filter(|i| s.painted_class(scene, *i).is_some()).count()
}

#[test]
fn ground_only_painting_stays_quick_on_dense_points() {
    // 100 points a square metre, 20 by 20 m.
    let n = 200;
    let mut s = open_points(grid(n, 0.1));
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut s, "k", ALT);
    s.run("seg.ground", &json!({ "mode": "only" })).unwrap();
    let (cx, cy) = (W / 2.0, H / 2.0);
    let took = stroke(&mut s, &[(cx - 120.0, cy - 120.0), (cx + 120.0, cy + 120.0)]);
    let count = painted(&s, n * n);
    assert!(count > 5_000, "{count} painted");
    assert!(took < 1.5, "the stroke took {took:.2} s");
}

#[test]
fn long_brush_and_lasso_strokes_stay_quick() {
    let n = 316;
    let total = n * n;
    let mut s = open_points(grid(n, 0.05));
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key(&mut s, "k");
    let path: Vec<(f32, f32)> = (0..1000).map(|i| (100.0 + (i % 100) as f32 * 10.0, 100.0 + (i / 100) as f32 * 60.0)).collect();
    let took = stroke(&mut s, &path);
    assert!(painted(&s, total) > 10_000);
    assert!(took < 1.5, "a 1,000-move brush took {took:.2} s");
    s.run("edit.undo", &Value::Null).unwrap();

    key_with(&mut s, "k", SHIFT);
    let (cx, cy) = (W / 2.0, H / 2.0);
    let ring: Vec<(f32, f32)> = (0..2000).map(|i| {
        let a = i as f32 / 2000.0 * std::f32::consts::TAU;
        (cx + a.cos() * 250.0, cy + a.sin() * 250.0)
    }).collect();
    let took = stroke(&mut s, &ring);
    let inside = painted(&s, total);
    assert!(inside > 10_000 && inside < total as usize, "{inside} painted");
    assert!(took < 1.5, "a 2,000-corner lasso took {took:.2} s");
}
