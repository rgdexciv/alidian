//! The Survey panel's Tracking tools, each saying what it needs, and a
//! change's card offering to show it in colour.

use alidian_core::analysis::{run, Grid, Job, MemoryCloud, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn cloud(s: &mut Session, name: &str) -> u32 {
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    s.scene_open(name, built.tree)
}

fn panel(s: &Session, id: &str) -> Value {
    let all: Value = serde_json::from_str(&s.snapshot("panels")).unwrap();
    all.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["widgets"].clone()
}

fn texts(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for key in ["text", "label", "title"] {
                if let Some(t) = m.get(key).and_then(Value::as_str) {
                    out.push(t.to_string());
                }
            }
            m.values().for_each(|x| texts(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| texts(x, out)),
        _ => {}
    }
}

fn says(s: &Session, id: &str, what: &str) -> bool {
    let mut all = Vec::new();
    texts(&panel(s, id), &mut all);
    all.iter().any(|t| t.contains(what))
}

fn find(v: &Value, w: &str, label: &str) -> Option<Value> {
    match v {
        Value::Object(m) if m.get("w").and_then(Value::as_str) == Some(w) && m.get("label").and_then(Value::as_str) == Some(label) => Some(v.clone()),
        Value::Object(m) => m.values().find_map(|x| find(x, w, label)),
        Value::Array(a) => a.iter().find_map(|x| find(x, w, label)),
        _ => None,
    }
}

fn dtm(s: &mut Session, scene: u32) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let g = Grid::new([0.0, 0.0], [20.0, 20.0], 1.0).unwrap();
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
}

#[test]
fn the_tracking_tools_say_what_they_need() {
    let mut s = Session::new();
    let later = cloud(&mut s, "june.las");
    s.run("survey.block", &json!({ "block": "tracking" })).unwrap();
    for need in ["Needs a design surface", "Select the zones", "Open an earlier scan"] {
        assert!(says(&s, "survey", need), "says {need}");
    }
    // The report needs nothing.
    let report = find(&panel(&s, "survey"), "action", "Make the report").expect("a report action");
    assert_eq!(report["what"], "report");
    // A design surface, a zone, an earlier scan.
    let earlier = cloud(&mut s, "may.las");
    s.run("survey.cloud", &json!({ "scene": later })).unwrap();
    dtm(&mut s, later);
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "z", "name": "Zone A", "shape": { "kind": "polygon", "points": [[1.0, 1.0, 0.0], [8.0, 1.0, 0.0], [8.0, 8.0, 0.0], [1.0, 8.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "z" })).unwrap();
    s.run("survey.set", &json!({ "key": "progress.tolerance", "value": 0.03 })).unwrap();
    s.run("survey.set", &json!({ "key": "change.tolerance", "value": 0.2 })).unwrap();
    let survey = panel(&s, "survey");
    assert_eq!(find(&survey, "button", "Measure progress").unwrap()["run"]["args"], json!({ "scene": later, "result": 1, "grid": 0, "tolerance": 0.03 }));
    assert_eq!(find(&survey, "button", "Detect change").unwrap()["run"]["args"], json!({ "a": earlier, "b": later, "tolerance": 0.2 }));
    assert!(says(&s, "survey", "Earlier scan"));
    // The tolerances keep to their ranges.
    s.run("survey.set", &json!({ "key": "change.tolerance", "value": 500.0 })).unwrap();
    assert_eq!(find(&panel(&s, "survey"), "button", "Detect change").unwrap()["run"]["args"]["tolerance"], json!(10.0));
    // Choosing the earlier scan: only another open cloud.
    assert!(s.run("survey.earlier", &json!({ "scene": 99 })).is_err());
    s.run("survey.earlier", &json!({ "scene": earlier })).unwrap();
}

#[test]
fn a_change_card_offers_its_colours() {
    let built = |shift: f64| {
        let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20) * 0.25, f64::from(i / 20) * 0.25, 0.0]).chain((0..50).map(|i| [shift, 1.0 + f64::from(i) * 0.02, 1.0])).collect();
        octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap()
    };
    let (before, after) = (built(1.0), built(4.0));
    let mut s = Session::new();
    let a = s.scene_open("may.las", before.tree.clone());
    let b = s.scene_open("june.las", after.tree.clone());
    for (id, c) in [(a, &before), (b, &after)] {
        for (k, chunk) in c.chunks.iter().enumerate() {
            s.node_load(id, k as u32, chunk.clone());
        }
    }
    for _ in 0..2 {
        s.run("analysis.change_detect", &json!({ "a": a, "b": b, "tolerance": 0.1 })).unwrap();
        for _ in 0..10 {
            for (job, scene, spec) in s.take_analyses() {
                let c = if scene == a { &before } else { &after };
                let spec: Job = serde_json::from_str(&spec).unwrap();
                let o = run(&spec, &MemoryCloud::new(&c.tree, &c.chunks), &mut |_| {}).unwrap();
                s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
            }
        }
    }
    let results = panel(&s, "results");
    let show = find(&results, "button", "Show in colour").expect("the older change offers its colours");
    assert_eq!(show["run"]["args"], json!({ "result": 1 }));
    assert!(says(&s, "results", "Shown in colour: green added, red removed, grey unchanged"));
}
