//! The Survey panel's Inspection tools, each saying what it needs, and a
//! deviation's card offering to show it in colour.

use alidian_core::analysis::{Grid, NamedGrid, Outcome};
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

fn button(v: &Value, label: &str) -> Option<Value> {
    match v {
        Value::Object(m) if m.get("w").and_then(Value::as_str) == Some("button") && m.get("label").and_then(Value::as_str) == Some(label) => m.get("run").cloned(),
        Value::Object(m) => m.values().find_map(|x| button(x, label)),
        Value::Array(a) => a.iter().find_map(|x| button(x, label)),
        _ => None,
    }
}

fn dtm(s: &mut Session, scene: u32, z: f32) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 1.0).unwrap();
    g.values.iter_mut().for_each(|v| *v = z);
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
}

#[test]
fn the_inspection_tools_say_what_they_need() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    s.run("survey.block", &json!({ "block": "inspection" })).unwrap();
    for need in ["Select a box", "Select a polygon", "Select a line", "Needs a DTM", "Mark places with the Point tool"] {
        assert!(says(&s, "survey", need), "says {need}");
    }
    // Deviation from a level is ready at once, with its settings.
    s.run("survey.set", &json!({ "key": "deviation.level", "value": 10.0 })).unwrap();
    s.run("survey.set", &json!({ "key": "deviation.tolerance", "value": 0.005 })).unwrap();
    assert_eq!(button(&panel(&s, "survey"), "Measure deviation").unwrap()["args"], json!({ "scene": a, "level": 10.0, "tolerance": 0.005 }));
    // A box, a polygon and a line drawn and selected; two DTMs; two Point marks.
    dtm(&mut s, a, 1.0);
    dtm(&mut s, a, 0.9);
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([
        { "id": "b", "name": "Pier", "shape": { "kind": "cuboid", "center": [5.0, 5.0, 1.0], "size": [1.0, 1.0, 2.0], "yaw": 0.0 } },
        { "id": "p", "name": "Slab", "shape": { "kind": "polygon", "points": [[1.0, 1.0, 0.0], [8.0, 1.0, 0.0], [8.0, 8.0, 0.0], [1.0, 8.0, 0.0]] } },
        { "id": "l", "name": "Span", "shape": { "kind": "polyline", "points": [[1.0, 10.0, 6.0], [18.0, 10.0, 6.0]] } }
    ]);
    v["measures"] = json!([{ "kind": "point", "name": "M1", "points": [[3.0, 3.0, 1.0]] }]);
    s.project_load(&v.to_string(), false).unwrap();
    for (k, id) in ["b", "p", "l"].iter().enumerate() {
        s.run("draw.select", &json!({ "id": id, "add": k > 0 })).unwrap();
    }
    s.run("survey.set", &json!({ "key": "deviation.from", "value": "polygon" })).unwrap();
    let survey = panel(&s, "survey");
    assert_eq!(button(&survey, "Measure deviation").unwrap()["args"], json!({ "scene": a, "polygon": true, "tolerance": 0.005 }));
    assert_eq!(button(&survey, "Measure verticality").unwrap()["args"], json!({ "scene": a }));
    assert_eq!(button(&survey, "Measure flatness").unwrap()["args"], json!({ "scene": a }));
    assert_eq!(button(&survey, "Measure clearance").unwrap()["args"], json!({ "scene": a, "reach": 5.0, "ground": { "result": 2, "grid": 0 } }));
    assert_eq!(button(&survey, "Find encroachments").unwrap()["args"], json!({ "scene": a, "above": 3.0, "ground": { "result": 2, "grid": 0 } }));
    assert_eq!(button(&survey, "Measure pavement").unwrap()["args"], json!({ "result": 2, "grid": 0, "every": 10.0, "width": 7.0 }));
    assert_eq!(button(&survey, "Measure overbreak").unwrap()["args"], json!({ "scene": a, "radius": 3.0, "every": 5.0, "slab": 0.5 }));
    // The newer DTM is now, the other then.
    assert_eq!(button(&survey, "Compare at marks").unwrap()["args"], json!({ "a": { "result": 1, "grid": 0 }, "b": { "result": 2, "grid": 0 } }));
    assert_eq!(button(&survey, "Change per cell").unwrap()["args"], json!({ "a": { "result": 2, "grid": 0 }, "b": { "result": 1, "grid": 0 } }));
    // From a grid.
    s.run("survey.set", &json!({ "key": "deviation.from", "value": "grid" })).unwrap();
    assert_eq!(button(&panel(&s, "survey"), "Measure deviation").unwrap()["args"], json!({ "scene": a, "result": 2, "grid": 0, "tolerance": 0.005 }));
    assert!(s.run("survey.set", &json!({ "key": "deviation.from", "value": "nowhere" })).is_err());
    // A grid that is not heights is no reference.
    s.run("analysis.slope", &json!({ "result": 2 })).unwrap();
    let no = s.run("analysis.deviation", &json!({ "scene": a, "result": 3, "grid": 0, "tolerance": 0.01 })).unwrap_err();
    assert!(no.contains("not a surface of heights"), "{no}");
}

#[test]
fn a_deviation_card_offers_its_colours() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    for _ in 0..2 {
        s.run("analysis.deviation", &json!({ "scene": a, "level": 0.0, "tolerance": 0.01 })).unwrap();
        let job = s.take_analyses()[0].0;
        let o = Outcome { message: "Deviation of 400 points.".into(), reference: Some(alidian_core::analysis::inspect::Reference::Level { z: 0.0 }), ..Outcome::default() };
        s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    }
    // The newest is shown; the first offers to be.
    let results = panel(&s, "results");
    let show = button(&results, "Show in colour").expect("the older deviation offers its colours");
    assert_eq!(show["args"], json!({ "result": 1 }));
    assert!(says(&s, "results", "Shown in colour: blue below -0.010 m, grey within, red above +0.010 m"));
}
