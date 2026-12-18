//! Change detection: two scans of a site, each point unchanged, added or
//! removed where the other scan covered it, clusters of change as boxes,
//! and a Change colour mode.

use alidian_core::analysis::{run, Job, MemoryCloud};
use alidian_core::color::Mode;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// Ground every 0.25 m over x 0..`width`, y 0..20 at 0 m, and 1 m crates
/// (their tops and sides, every 10 cm) at each of `crates`.
fn site(width: f64, crates: &[[f64; 2]]) -> Built {
    let mut p: Vec<[f64; 3]> = Vec::new();
    let (nx, ny) = ((width / 0.25) as i32, 80);
    for i in 0..nx {
        for j in 0..ny {
            p.push([f64::from(i) * 0.25 + 0.1, f64::from(j) * 0.25 + 0.1, 0.0]);
        }
    }
    for c in crates {
        for i in 0..=10 {
            for j in 0..=10 {
                let (u, v) = (f64::from(i) * 0.1, f64::from(j) * 0.1);
                p.push([c[0] + u, c[1] + v, 1.0]);
                p.push([c[0] + u, c[1], v]);
                p.push([c[0] + u, c[1] + 1.0, v]);
                p.push([c[0], c[1] + u, v]);
                p.push([c[0] + 1.0, c[1] + u, v]);
            }
        }
    }
    octree::build(&mut MemSource::new(p), &BuildOpts::default(), &mut |_| {}).unwrap()
}

/// Run the queued jobs of a chain against their clouds until none is left.
fn drive(s: &mut Session, clouds: &[(u32, &Built)]) {
    for _ in 0..10 {
        let queued = s.take_analyses();
        if queued.is_empty() {
            return;
        }
        for (job, scene, spec) in queued {
            let built = clouds.iter().find(|(id, _)| *id == scene).map(|(_, b)| *b).expect("a known cloud");
            let spec: Job = serde_json::from_str(&spec).unwrap();
            match run(&spec, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}) {
                Ok(o) => s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap(),
                Err(why) => s.analysis_failed(job, &why),
            }
        }
    }
}

fn last(s: &Session) -> Value {
    let all: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    all["results"].as_array().and_then(|r| r.last().cloned()).unwrap()
}

#[test]
fn a_new_box_is_added_and_a_gone_one_removed() {
    let before = site(20.0, &[[5.0, 5.0]]);
    let after = site(20.0, &[[15.0, 15.0]]);
    let mut s = Session::new();
    let a = s.scene_open("week 1.las", before.tree.clone());
    let b = s.scene_open("week 2.las", after.tree.clone());
    for (k, chunk) in after.chunks.iter().enumerate() {
        s.node_load(b, k as u32, chunk.clone());
    }
    for (k, chunk) in before.chunks.iter().enumerate() {
        s.node_load(a, k as u32, chunk.clone());
    }
    assert!(s.run("analysis.change_detect", &json!({ "a": a, "b": a, "tolerance": 0.1 })).unwrap_err().contains("two"));
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    drive(&mut s, &[(a, &before), (b, &after)]);
    let r = last(&s);
    assert_eq!(r["title"], "Change detection", "{r}");
    assert_eq!(r["failed"], false, "{}", r["message"]);
    let message = r["message"].as_str().unwrap();
    assert!(message.starts_with("week 2.las against week 1.las, within 0.1 m:"), "{message}");
    assert!(message.contains("added in 1 cluster") && message.contains("removed in 1 cluster"), "{message}");
    // The clusters are drawn as boxes where the crates came and went.
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let objects = project["objects"].as_array().unwrap();
    let added = objects.iter().find(|o| o["label"] == "added").expect("an added box");
    let removed = objects.iter().find(|o| o["label"] == "removed").expect("a removed box");
    assert!((added["shape"]["center"][0].as_f64().unwrap() - 15.5).abs() < 0.3, "{added}");
    assert!((removed["shape"]["center"][0].as_f64().unwrap() - 5.5).abs() < 0.3, "{removed}");
    // Shown in colour: the gone crate red in the earlier scan, the new one green in the later.
    assert_eq!(s.color_mode(), Mode::Change);
    let colour_at = |scene: u32, built: &Built, x: f64, y: f64, z: f64| -> [u8; 4] {
        let origin = built.tree.origin;
        for (k, chunk) in built.chunks.iter().enumerate() {
            let rgba = s.painted_rgba((scene << 24) | k as u32, &vec![[0, 0, 0, 255]; chunk.len()]).expect("painted");
            for (p, c) in chunk.pos.iter().zip(&rgba) {
                let w = [origin[0] + f64::from(p[0]), origin[1] + f64::from(p[1]), origin[2] + f64::from(p[2])];
                if (w[0] - x).abs() < 0.06 && (w[1] - y).abs() < 0.06 && (w[2] - z).abs() < 0.06 {
                    return *c;
                }
            }
        }
        panic!("no point at {x} {y} {z}");
    };
    let gone = colour_at(a, &before, 5.5, 5.5, 1.0);
    assert!(gone[0] > gone[1] + 80, "removed: red {gone:?}");
    let new = colour_at(b, &after, 15.5, 15.5, 1.0);
    assert!(new[1] > new[0] + 60, "added: green {new:?}");
    let ground = colour_at(b, &after, 10.1, 10.1, 0.0);
    assert!((i32::from(ground[0]) - i32::from(ground[1])).abs() < 12, "unchanged: grey {ground:?}");
}

#[test]
fn places_only_one_scan_covers_are_not_change() {
    // The later scan covers only the west half.
    let before = site(20.0, &[]);
    let after = site(10.0, &[]);
    let mut s = Session::new();
    let a = s.scene_open("week 1.las", before.tree.clone());
    let b = s.scene_open("week 2.las", after.tree.clone());
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    drive(&mut s, &[(a, &before), (b, &after)]);
    let message = last(&s)["message"].as_str().unwrap().to_string();
    assert!(message.contains(", 0 points removed"), "{message}");
    assert!(message.contains("where week 2.las has no points"), "{message}");
}

#[test]
fn the_chain_stops_when_a_cloud_closes() {
    let before = site(20.0, &[]);
    let after = site(20.0, &[[15.0, 15.0]]);
    let mut s = Session::new();
    let a = s.scene_open("week 1.las", before.tree.clone());
    let b = s.scene_open("week 2.las", after.tree.clone());
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    // The first step (the earlier scan's occupancy) is under way when the later scan is closed.
    let first = s.take_analyses();
    s.scene_close(b);
    let spec: Job = serde_json::from_str(&first[0].2).unwrap();
    let o = run(&spec, &MemoryCloud::new(&before.tree, &before.chunks), &mut |_| {}).unwrap();
    s.analysis_done(first[0].0, &serde_json::to_string(&o).unwrap()).unwrap();
    assert!(s.take_analyses().is_empty(), "nothing more runs");
    let r = last(&s);
    assert_eq!(r["failed"], true);
    assert!(r["message"].as_str().unwrap().contains("closed"), "{}", r["message"]);
    assert_ne!(s.color_mode(), Mode::Change);
}
