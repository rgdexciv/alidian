//! Analyses as jobs: what goes to a cloud's worker, what comes back, and
//! what the engine makes of it.

use datum_core::analysis::{run, Cloud, Job, MemoryCloud, Outcome};
use datum_core::io::MemSource;
use datum_core::octree::{self, BuildOpts, Built};
use datum_core::session::Session;
use serde_json::{json, Value};

/// 3,000 points: ground (class 2) and, a third of them, buildings (6).
fn site() -> Built {
    let points: Vec<[f64; 3]> = (0..3000).map(|i| [f64::from(i % 60), f64::from(i / 60), 0.0]).collect();
    let mut built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    for chunk in &mut built.chunks {
        chunk.class = chunk.index.iter().map(|i| if i % 3 == 0 { 6 } else { 2 }).collect();
    }
    built
}

#[test]
fn a_summary_counts_points_by_class() {
    let built = site();
    let cloud = MemoryCloud { origin: built.tree.origin, chunks: &built.chunks };
    let outcome = run(&Job::Summary, &cloud, &mut |_| {}).unwrap();
    let table = &outcome.tables[0];
    assert_eq!(table.columns, ["Class", "Points", "Share"]);
    assert_eq!(table.rows, vec![vec!["2 Ground".to_string(), "2000".into(), "66.7%".into()], vec!["6 Building".to_string(), "1000".into(), "33.3%".into()]]);
    assert!(outcome.message.contains("3000 points"), "{}", outcome.message);
    assert_eq!(cloud.count(), 3000);
}

#[test]
fn jobs_and_outcomes_round_trip() {
    for job in [Job::Summary, Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }] {
        let text = serde_json::to_string(&job).unwrap();
        assert_eq!(serde_json::from_str::<Job>(&text).unwrap(), job);
    }
    let outcome = Outcome { message: "done".into(), changed: vec![3, 4], updated: 12, ..Outcome::default() };
    let back: Outcome = serde_json::from_str(&serde_json::to_string(&outcome).unwrap()).unwrap();
    assert_eq!(back, outcome);
    assert!(serde_json::from_str::<Job>(r#"{"kind":"fly"}"#).is_err());
}

fn results(s: &Session) -> Vec<Value> {
    serde_json::from_str::<Value>(&s.snapshot("analysis")).unwrap()["results"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_finished_analysis_is_a_result_and_reloads_parts() {
    let built = site();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(1200.0, 800.0);
    let scene = s.scene_open("site.las", built.tree.clone());
    for _ in 0..40 {
        s.update(1.5, 800.0);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    assert!(s.run("analysis.run", &json!({ "job": { "kind": "fly" } })).is_err());
    s.run("analysis.run", &json!({ "job": { "kind": "summary" } })).unwrap();
    let queued = s.take_analyses();
    assert_eq!(queued.len(), 1);
    let (job, to, spec) = queued[0].clone();
    assert_eq!(to, scene);
    assert_eq!(serde_json::from_str::<Job>(&spec).unwrap(), Job::Summary);
    assert!(s.take_analyses().is_empty(), "handed over once");

    let outcome = Outcome { message: "Counted.".into(), changed: vec![0], updated: 5, ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    let r = results(&s);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0]["message"], "Counted.");
    s.update(1.5, 800.0);
    assert!(s.node_wanted().iter().any(|(sc, n)| *sc == scene && *n == 0), "a changed part is read again");

    // A job that failed says why, and is a result too.
    s.run("analysis.run", &json!({ "job": { "kind": "summary" } })).unwrap();
    let (job, _, _) = s.take_analyses()[0].clone();
    s.analysis_failed(job, "The cloud was closed.");
    assert_eq!(results(&s).len(), 2);
    assert!(results(&s)[1]["message"].as_str().unwrap().contains("closed"));
    // Without a cloud there is nothing to analyse.
    let mut empty = Session::new();
    assert!(empty.run("analysis.run", &json!({ "job": { "kind": "summary" } })).unwrap_err().contains("cloud"));
}
