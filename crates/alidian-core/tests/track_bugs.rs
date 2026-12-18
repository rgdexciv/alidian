//! Bugs found after the Tracking review: steps of a chain run by hand, zones
//! past the limit cut without a word, removed boxes crowded out, a picture
//! left out unsaid, noise coloured as change, a failed step that does not
//! name its scan, a damaged occupancy, and a change table of text.

use alidian_core::analysis::inspect::FoundBox;
use alidian_core::analysis::track::Occupancy;
use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn build(points: Vec<[f64; 3]>, class: Vec<u8>) -> Built {
    octree::build(&mut MemSource::new(points).with_class(class), &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn flat(x0: f64, x1: f64) -> Vec<[f64; 3]> {
    let mut p = Vec::new();
    for i in 0..(((x1 - x0) / 0.25) as i32) {
        for j in 0..80 {
            p.push([x0 + f64::from(i) * 0.25 + 0.1, f64::from(j) * 0.25 + 0.1, 0.0]);
        }
    }
    p
}

fn open(s: &mut Session, name: &str, b: &Built) -> u32 {
    let id = s.scene_open(name, b.tree.clone());
    for (k, chunk) in b.chunks.iter().enumerate() {
        s.node_load(id, k as u32, chunk.clone());
    }
    id
}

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
fn chain_steps_cannot_be_run_by_hand() {
    let mut s = Session::new();
    let a = open(&mut s, "a.las", &build(flat(0.0, 5.0), vec![2; 1600]));
    for job in [json!({ "kind": "occupancy", "voxel": 0.05 }), json!({ "kind": "compare", "name": "a", "other_name": "b", "found": "added", "other": null, "own": false }), json!({ "kind": "change_detect", "earlier": "a", "later": "b", "tolerance": 0.1 })] {
        let no = s.run("analysis.run", &json!({ "scene": a, "job": job })).unwrap_err();
        assert!(no.contains("own tool"), "{no}");
    }
}

#[test]
fn more_than_a_hundred_zones_are_refused_not_cut() {
    let mut s = Session::new();
    let a = open(&mut s, "a.las", &build(flat(0.0, 5.0), vec![2; 1600]));
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: Grid::new([0.0, 0.0], [20.0, 20.0], 1.0).unwrap() }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = Value::Array((0..101).map(|k| json!({ "id": format!("z{k}"), "name": format!("Zone {k}"), "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]] } })).collect());
    s.project_load(&v.to_string(), false).unwrap();
    for k in 0..101 {
        s.run("draw.select", &json!({ "id": format!("z{k}"), "add": k > 0 })).unwrap();
    }
    let no = s.run("analysis.progress", &json!({ "scene": a, "result": 1, "grid": 0, "tolerance": 0.05 })).unwrap_err();
    assert!(no.contains("101"), "{no}");
    assert!(s.take_analyses().is_empty());
}

/// A change detection whose steps give back these boxes and counts.
fn faked(added: usize, removed: usize, failure_at: Option<usize>) -> Session {
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &build(flat(0.0, 5.0), vec![2; 1600]));
    let b = open(&mut s, "week 2.las", &build(flat(0.0, 5.0), vec![2; 1600]));
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    let boxes = |n: usize, kind: &str, x: f64| -> Vec<FoundBox> { (0..n).map(|k| FoundBox { center: [x + k as f64 * 2.0, 5.0, 0.5], size: [1.0, 1.0, 1.0], height: 1.0, points: 50 + k as u64, kind: kind.into(), width: 1.0 }).collect() };
    for step in 0..3 {
        let (job, _, _) = s.take_analyses().remove(0);
        if failure_at == Some(step) {
            s.analysis_failed(job, "The scan fills more than 2000000 voxels of 0.05 m: use a larger tolerance, or clip the scans.");
            return s;
        }
        let o = match step {
            0 => Outcome { occupancy: Some(Occupancy::default()), ..Outcome::default() },
            1 => Outcome { occupancy: Some(Occupancy::default()), boxes: boxes(added, "added", 0.0), change: Some([1000, 4000, 7, added as u64 + 50]), ..Outcome::default() },
            _ => Outcome { boxes: boxes(removed, "removed", 2000.0), change: Some([900, 3000, 5, removed as u64 + 50]), ..Outcome::default() },
        };
        s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    }
    s
}

#[test]
fn added_and_removed_boxes_share_the_drawing() {
    let s = faked(400, 400, None);
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let count = |label: &str| project["objects"].as_array().unwrap().iter().filter(|o| o["label"] == label).count();
    let (added, removed) = (count("added"), count("removed"));
    assert!(added >= 200 && removed >= 200 && added + removed <= 500, "{added} added, {removed} removed");
    let message = last(&s)["message"].as_str().unwrap().to_string();
    assert!(message.contains("The 500 largest of 900 clusters are drawn"), "{message}");
}

#[test]
fn the_change_table_holds_numbers() {
    let s = faked(3, 2, None);
    let r = last(&s);
    let table = &r["tables"][0];
    let columns: Vec<&str> = table["columns"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert_eq!(columns, ["Scan", "Unchanged", "Added", "Removed", "Where the other has no points", "Clusters"]);
    for row in table["rows"].as_array().unwrap() {
        for cell in row.as_array().unwrap().iter().skip(1).filter_map(Value::as_str).filter(|c| !c.is_empty()) {
            assert!(cell.parse::<u64>().is_ok(), "{cell} in {row}");
        }
    }
}

#[test]
fn a_failed_step_names_the_scan_it_read() {
    for (step, name) in [(0, "week 1.las"), (1, "week 2.las"), (2, "week 1.las")] {
        let s = faked(1, 1, Some(step));
        let r = last(&s);
        assert_eq!(r["failed"], true);
        let message = r["message"].as_str().unwrap();
        assert!(message.contains(&format!("reading {name}: The scan fills")), "{message}");
    }
}

#[test]
fn an_unusable_picture_is_said_in_the_report() {
    let s = Session::new();
    let html = s.report_html("2026-12-16", Some("data:image/png;base64,@@@"));
    assert!(!html.contains("<img"));
    assert!(html.contains("The view's picture could not be included"), "the report says the picture is missing");
    assert!(!Session::new().report_html("2026-12-16", None).contains("could not be included"));
}

#[test]
fn a_damaged_occupancy_says_so() {
    let no = serde_json::from_value::<Occupancy>(json!({ "origin": [0.0, 0.0, 0.0], "voxel": 0.1, "filled": { "n": 2, "data": "!!" }, "covered": { "n": 0, "data": "" } })).unwrap_err().to_string();
    assert!(no.contains("occupancy could not be read"), "{no}");
}

#[test]
fn noise_points_are_not_coloured_as_change() {
    // The earlier scan has ground and noise a metre up at one spot; the later, ground alone.
    let mut p = flat(0.0, 10.0);
    let mut class = vec![2u8; p.len()];
    for k in 0..30 {
        p.push([5.0 + f64::from(k) * 0.01, 5.0, 1.0]);
        class.push(7);
    }
    let (earlier, later) = (build(p, class), build(flat(0.0, 10.0), vec![2; 3200]));
    let mut s = Session::new();
    let a = open(&mut s, "week 1.las", &earlier);
    let b = open(&mut s, "week 2.las", &later);
    s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
    drive(&mut s, &[(a, &earlier), (b, &later)]);
    let mut noise = 0;
    for (k, chunk) in earlier.chunks.iter().enumerate() {
        let rgba = s.painted_rgba((a << 24) | k as u32, &vec![[0, 0, 0, 255]; chunk.len()]).expect("painted");
        for (c, class) in rgba.iter().zip(&chunk.class) {
            if *class == 7 {
                noise += 1;
                assert!(c[0] < c[1] + 40, "noise painted as removed: {c:?}");
            }
        }
    }
    assert_eq!(noise, 30);
}
