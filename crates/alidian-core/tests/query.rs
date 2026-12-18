//! Queries ask the cloud itself, every point of it, and answer with numbers:
//! the height at a place, what is inside a box or outline, a section along a
//! line, the nearest point, the classes, an even sample. A query changes
//! nothing and adds no result.

use alidian_core::analysis::query::{answer, Ask};
use alidian_core::analysis::{run, Job, MemoryCloud, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

const C: [f64; 3] = [512_000.0, 4_649_000.0, 100.0];

/// A 21 x 21 ground grid one metre apart at height 100 (class 2), and a cube
/// of 5 x 5 x 5 points half a metre apart, 2 m across, from (10, 10, 100)
/// (class 6).
fn site() -> Built {
    let mut points = Vec::new();
    let mut class = Vec::new();
    for y in 0..21 {
        for x in 0..21 {
            points.push([C[0] + f64::from(x), C[1] + f64::from(y), C[2]]);
            class.push(2);
        }
    }
    for k in 0..5 {
        for j in 0..5 {
            for i in 0..5 {
                points.push([C[0] + 10.0 + f64::from(i) * 0.5, C[1] + 10.0 + f64::from(j) * 0.5, C[2] + f64::from(k) * 0.5]);
                class.push(6);
            }
        }
    }
    let opts = BuildOpts { grid: 4, max_leaf: 64, ..BuildOpts::default() };
    octree::build(&mut MemSource::new(points).with_class(class), &opts, &mut |_| {}).unwrap()
}

fn ask(built: &Built, a: Value) -> Value {
    let ask: Ask = serde_json::from_value(a.clone()).unwrap_or_else(|e| panic!("{a} reads as a query: {e}"));
    answer(&ask, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap_or_else(|e| panic!("{a}: {e}"))
}

fn near(a: &Value, b: f64) -> bool {
    a.as_f64().is_some_and(|v| (v - b).abs() < 1e-6)
}

#[test]
fn the_cloud_has_parts() {
    assert!(site().chunks.len() > 4, "the cloud is split into parts, so queries must reach across them");
}

#[test]
fn height_at_a_place() {
    let b = site();
    let h = ask(&b, json!({ "query": "height", "at": [C[0] + 10.0, C[1] + 10.0], "radius": 0.3 }));
    assert!(near(&h["ground"], 100.0), "{h}");
    assert!(near(&h["lowest"], 100.0) && near(&h["highest"], 102.0), "{h}");
    // The ground point there, and the cube's column of 5 at its corner.
    assert_eq!(h["count"], 6, "{h}");
    let open = ask(&b, json!({ "query": "height", "at": [C[0] + 3.0, C[1] + 3.0] }));
    assert_eq!(open["count"], 1);
    assert!(near(&open["mean"], 100.0));
    let none = ask(&b, json!({ "query": "height", "at": [C[0] - 50.0, C[1]] }));
    assert_eq!(none["count"], 0);
    assert!(none["lowest"].is_null());
}

#[test]
fn region_counts_by_class() {
    let b = site();
    let r = ask(&b, json!({ "query": "region", "min": [C[0] + 9.75, C[1] + 9.75], "max": [C[0] + 12.25, C[1] + 12.25] }));
    // The cube's 125, and the ground points at 10..12 by 10..12: 3 x 3.
    assert_eq!(r["count"], 134, "{r}");
    assert_eq!(r["classes"]["6 Building"], 125);
    assert_eq!(r["classes"]["2 Ground"], 9);
    assert!(near(&r["height"]["low"], 100.0) && near(&r["height"]["high"], 102.0));
    assert!(near(&r["filled"]["min"][0], C[0] + 10.0) && near(&r["filled"]["max"][1], C[1] + 12.0));
    assert!(near(&r["area"], 6.25));
    assert!(near(&r["density"], 134.0 / 6.25));
    // A height range keeps to it.
    let top = ask(&b, json!({ "query": "region", "min": [C[0] + 9.75, C[1] + 9.75], "max": [C[0] + 12.25, C[1] + 12.25], "z": [101.75, 103.0] }));
    assert_eq!(top["count"], 25);
    // An outline: a triangle whose long side runs at x + y = 20.25.
    let tri = ask(&b, json!({ "query": "region", "polygon": [[C[0] - 0.5, C[1] - 0.5], [C[0] + 20.75, C[1] - 0.5], [C[0] - 0.5, C[1] + 20.75]] }));
    // Ground points with x + y <= 20 (231), and the cube's column at (10, 10).
    assert_eq!(tri["count"], 236, "{tri}");
    assert!(near(&tri["area"], 0.5 * 21.25 * 21.25));
}

#[test]
fn a_section_follows_the_line() {
    let b = site();
    let s = ask(&b, json!({ "query": "section", "line": [[C[0], C[1] + 11.0], [C[0] + 20.0, C[1] + 11.0]], "width": 0.6, "step": 1.0 }));
    let rows = s["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 21, "a row every metre from 0 to 20");
    let at = |d: f64| rows.iter().find(|r| near(&r["along"], d)).unwrap().clone();
    assert!(near(&at(5.0)["highest"], 100.0) && near(&at(5.0)["ground"], 100.0));
    assert!(near(&at(11.0)["highest"], 102.0), "the cube stands at 10..12 along: {}", at(11.0));
    assert!(near(&s["step"], 1.0));
    // Too many rows: the step is widened, and it says so.
    let long = ask(&b, json!({ "query": "section", "line": [[C[0], C[1]], [C[0] + 20.0, C[1]]], "step": 0.001 }));
    assert!(long["rows"].as_array().unwrap().len() <= 2_000);
    assert!(long["step"].as_f64().unwrap() > 0.001);
    assert!(long["note"].as_str().unwrap().contains("widened"));
}

#[test]
fn the_nearest_point() {
    let b = site();
    let n = ask(&b, json!({ "query": "nearest", "to": [C[0] + 3.2, C[1] + 4.1, C[2] + 0.5] }));
    assert!(near(&n["place"][0], C[0] + 3.0) && near(&n["place"][1], C[1] + 4.0) && near(&n["place"][2], C[2]), "{n}");
    assert!((n["distance"].as_f64().unwrap() - (0.04f64 + 0.01 + 0.25).sqrt()).abs() < 1e-6);
    assert_eq!(n["class"], "2 Ground");
}

#[test]
fn classes_of_the_whole_cloud() {
    let b = site();
    let c = ask(&b, json!({ "query": "classes" }));
    assert_eq!(c["count"], 441 + 125);
    assert_eq!(c["classes"]["2 Ground"], 441);
    assert_eq!(c["classes"]["6 Building"], 125);
}

#[test]
fn a_sample_is_spread_and_capped() {
    let b = site();
    let s = ask(&b, json!({ "query": "sample", "min": [C[0] - 1.0, C[1] - 1.0], "max": [C[0] + 21.0, C[1] + 21.0], "count": 50 }));
    let points = s["points"].as_array().unwrap();
    assert_eq!(points.len(), 50);
    assert_eq!(s["of"], 566);
    let xs: Vec<f64> = points.iter().map(|p| p["place"][0].as_f64().unwrap()).collect();
    let spread = xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
    assert!(spread > 15.0, "spread across the place: {spread}");
    assert!(points.iter().all(|p| p["class"].is_string()));
    let all = ask(&b, json!({ "query": "sample", "min": [C[0] - 1.0, C[1] - 1.0], "max": [C[0] + 21.0, C[1] + 21.0], "count": 5000 }));
    assert_eq!(all["asked"], 1_000, "1,000 at most are asked for");
    assert_eq!(all["points"].as_array().unwrap().len(), 566, "and no more than there are");
}

#[test]
fn bad_asks_are_refused() {
    let b = site();
    let cloud = MemoryCloud::new(&b.tree, &b.chunks);
    for bad in [
        json!({ "query": "height", "at": [C[0], C[1]], "radius": 0 }),
        json!({ "query": "region", "polygon": [[0.0, 0.0], [1.0, 1.0]] }),
        json!({ "query": "region" }),
        json!({ "query": "region", "min": [5.0, 5.0], "max": [1.0, 1.0] }),
        json!({ "query": "section", "line": [[0.0, 0.0]] }),
        json!({ "query": "sample", "min": [0.0, 0.0], "max": [1.0, 1.0], "count": 0 }),
        json!({ "query": "region", "min": [0.0, 0.0], "max": [1.0, 1.0], "z": [5.0, 1.0] }),
    ] {
        let ask: Ask = serde_json::from_value(bad.clone()).unwrap_or_else(|e| panic!("{bad}: {e}"));
        assert!(answer(&ask, &cloud, &mut |_| {}).is_err(), "{bad} is refused");
    }
    assert!(serde_json::from_value::<Ask>(json!({ "query": "volume" })).is_err());
}

// --- through the session, as an agent asks -----------------------------------

fn session(b: &Built) -> (Session, u32) {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", b.tree.clone());
    s.run("agents.allow", &json!({ "on": true })).unwrap();
    s.run("agents.level", &json!({ "level": "look" })).unwrap();
    (s, scene)
}

/// What the cloud's worker does: run the job over every part.
fn work(s: &mut Session, b: &Built) {
    for (job, _, spec) in s.take_analyses() {
        let job_spec: Job = serde_json::from_str(&spec).unwrap();
        let out: Outcome = run(&job_spec, &MemoryCloud::new(&b.tree, &b.chunks), &mut |_| {}).unwrap();
        s.analysis_done(job, &serde_json::to_string(&out).unwrap()).unwrap();
    }
}

fn agent(s: &mut Session, tool: &str, args: Value) -> Value {
    let reply = s.agent(&json!({ "tool": tool, "args": args, "agent": "Test agent" }));
    assert_eq!(reply["ok"], true, "{reply}");
    reply["value"].clone()
}

#[test]
fn queries_reach_parts_that_are_not_loaded_and_change_nothing() {
    let b = site();
    let (mut s, _) = session(&b);
    assert_eq!(s.loaded_keys().len(), 0, "no part of the cloud is loaded in the session");
    let asked = agent(&mut s, "run", json!({ "id": "query.ask", "args": { "ask": { "query": "classes" } } }));
    let n = asked["value"]["query"].as_u64().expect("the query's number comes back");
    let waiting = agent(&mut s, "answer", json!({ "query": n }));
    assert_eq!(waiting["done"], false);
    work(&mut s, &b);
    let done = agent(&mut s, "answer", json!({ "query": n }));
    assert_eq!(done["done"], true, "{done}");
    assert_eq!(done["answer"]["count"], 566);
    let analysis: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert_eq!(analysis["results"].as_array().unwrap().len(), 0, "a query adds no result");
    assert!(s.process_log().is_empty(), "nor a step of the processing log");
    // Unknown numbers say so.
    let reply = s.agent(&json!({ "tool": "answer", "args": { "query": 999 } }));
    assert!(reply["error"].as_str().unwrap().contains("newest 32"));
}

#[test]
fn a_query_on_a_busy_or_closed_cloud_says_so() {
    let b = site();
    let (mut s, scene) = session(&b);
    let n = s.run("query.ask", &json!({ "ask": { "query": "classes" } })).unwrap()["query"].as_u64().unwrap();
    let why = s.run("query.ask", &json!({ "ask": { "query": "classes" } })).unwrap_err();
    assert!(why.contains("busy"), "{why}");
    let reply = s.run("query.ask", &json!({ "ask": { "query": "height", "at": [0.0, 0.0], "radius": -1 } }));
    assert!(reply.is_err(), "a bad ask is refused before it is queued");
    s.scene_close(scene);
    let a = agent(&mut s, "answer", json!({ "query": n }));
    assert_eq!(a["done"], true);
    assert!(a["error"].as_str().unwrap().contains("closed"), "{a}");
}
