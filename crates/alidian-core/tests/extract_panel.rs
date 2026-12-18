//! The Survey panel's Extraction tools, each saying what it needs, and
//! saving the drawing's polygons as OBJ.

use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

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

fn says(s: &Session, what: &str) -> bool {
    let mut all = Vec::new();
    texts(&panel(s, "survey"), &mut all);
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

#[test]
fn the_extraction_tools_say_what_they_need() {
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [f64::from(i % 20), f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let a = s.scene_open("street.las", built.tree);
    s.run("survey.block", &json!({ "block": "extraction" })).unwrap();
    assert!(says(&s, "Select a polygon"), "the zone finders need one");
    assert!(says(&s, "Needs a DTM"), "curbs need one");
    // A DTM, and a zone drawn and selected.
    s.run("analysis.run", &json!({ "scene": a, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let mut g = Grid::new([0.0, 0.0], [20.0, 20.0], 0.1).unwrap();
    g.values.iter_mut().for_each(|v| *v = 0.0);
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: g }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = json!([{ "id": "z", "name": "Main St", "shape": { "kind": "polygon", "points": [[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 20.0, 0.0], [0.0, 20.0, 0.0]] } }]);
    s.project_load(&v.to_string(), false).unwrap();
    s.run("draw.select", &json!({ "id": "z" })).unwrap();
    let survey = panel(&s, "survey");
    let ground = json!({ "result": 1, "grid": 0 });
    assert_eq!(find(&survey, "button", "Find poles, signs and trees").unwrap()["run"]["args"], json!({ "scene": a, "above": 0.5, "ground": ground }));
    assert_eq!(find(&survey, "button", "Trace curbs").unwrap()["run"]["args"], json!({ "result": 1, "grid": 0, "low": 0.05, "high": 0.35 }));
    assert_eq!(find(&survey, "button", "Find wires").unwrap()["run"]["args"], json!({ "scene": a, "above": 3.0, "ground": ground }));
    assert_eq!(find(&survey, "button", "Find walls, floors and roofs").unwrap()["run"]["args"], json!({ "scene": a, "least": 500 }));
    s.run("survey.set", &json!({ "key": "planes.least", "value": 50 })).unwrap();
    s.run("survey.set", &json!({ "key": "curbs.low", "value": 0.08 })).unwrap();
    let survey = panel(&s, "survey");
    assert_eq!(find(&survey, "button", "Find walls, floors and roofs").unwrap()["run"]["args"]["least"], 50);
    assert_eq!(find(&survey, "button", "Trace curbs").unwrap()["run"]["args"]["low"], 0.08);
    // The drawing's polygons can be saved as OBJ.
    assert_eq!(find(&survey, "action", "Save OBJ").expect("a Save OBJ action")["what"], "save-obj");
}
