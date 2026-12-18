//! What the Engineering review found: tools that drifted onto derived grids,
//! polygon area off the grid said nowhere, mirrored sections, sections lost
//! on a reload, derived grids drawn as heights, volumes against a surface out
//! of reach, wrapping counts, a profile's length, and charts without axes.

use alidian_core::analysis::chart::sections;
use alidian_core::analysis::volume::{stockpile, volume, Against};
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

fn plane(cols: usize, z: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [cols as f64, cols as f64], 1.0).unwrap();
    for r in 0..g.rows {
        for c in 0..g.cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, z(x, y) as f32);
        }
    }
    g
}

/// A DTM result made of `grid`.
fn dtm(s: &mut Session, scene: u32, grid: Grid) {
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "dtm" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let o = Outcome { message: "A DTM.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&o).unwrap()).unwrap();
}

fn draw(s: &mut Session, objects: Value, select: &[&str]) {
    let mut v: Value = serde_json::from_str(&s.project_json()).unwrap();
    v["objects"] = objects;
    s.project_load(&v.to_string(), false).unwrap();
    for (k, id) in select.iter().enumerate() {
        s.run("draw.select", &json!({ "id": id, "add": k > 0 })).unwrap();
    }
}

fn results(s: &Session) -> Vec<Value> {
    serde_json::from_str::<Value>(&s.snapshot("analysis")).unwrap()["results"].as_array().cloned().unwrap_or_default()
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

fn all_texts(s: &Session, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    texts(&panel(s, id), &mut out);
    out
}

fn button(v: &Value, label: &str) -> Option<Value> {
    match v {
        Value::Object(m) if m.get("w").and_then(Value::as_str) == Some("button") && m.get("label").and_then(Value::as_str) == Some(label) => m.get("run").cloned(),
        Value::Object(m) => m.values().find_map(|x| button(x, label)),
        Value::Array(a) => a.iter().find_map(|x| button(x, label)),
        _ => None,
    }
}

fn find_w(v: &Value, w: &str, out: &mut Vec<Value>) {
    match v {
        Value::Object(m) => {
            if m.get("w").and_then(Value::as_str) == Some(w) {
                out.push(v.clone());
            }
            m.values().for_each(|x| find_w(x, w, out));
        }
        Value::Array(a) => a.iter().for_each(|x| find_w(x, w, out)),
        _ => {}
    }
}

fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 3]> {
    vec![[x0, y0, 0.0], [x1, y0, 0.0], [x1, y1, 0.0], [x0, y1, 0.0]]
}

#[test]
fn a_tool_keeps_to_the_dtm_after_a_slope_is_made() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, plane(40, |x, y| 100.0 + 0.1 * x + 0.05 * y));
    draw(&mut s, json!([{ "id": "pad", "name": "Pad", "shape": { "kind": "polygon", "points": square(10.0, 10.0, 16.0, 16.0) } }]), &["pad"]);
    s.run("analysis.slope", &json!({ "result": 1 })).unwrap();
    s.run("survey.block", &json!({ "block": "engineering" })).unwrap();
    s.run("survey.set", &json!({ "key": "volume.level", "value": 99.0 })).unwrap();
    let survey = panel(&s, "survey");
    assert_eq!(button(&survey, "Measure volume").unwrap()["args"]["result"], 1, "still the DTM, not the newer Slope");
    assert!(!all_texts(&s, "survey").iter().any(|t| t.contains("Slope of")), "only surfaces of heights are offered");
    // Asked for by hand, a grid that is not heights is refused.
    let no = s.run("analysis.volume", &json!({ "result": 2, "grid": 0, "level": 99.0 })).unwrap_err();
    assert!(no.contains("not a surface of heights"), "{no}");
    // The result names the grid it was measured on.
    s.run("analysis.volume", &json!({ "result": 1, "level": 99.0 })).unwrap();
    let message = results(&s).last().unwrap()["message"].as_str().unwrap().to_string();
    assert!(message.ends_with("From DTM of a.las (result 1)."), "{message}");
}

#[test]
fn a_polygon_partly_off_the_grid_says_so() {
    let g = plane(20, |_, _| 1.0);
    let v = volume(&g, &square(10.0, 10.0, 30.0, 30.0), Against::Level(0.0)).unwrap();
    assert!((v.area - 100.0).abs() < 1e-9, "{v:?}");
    assert!((v.off_area - 300.0).abs() < 1e-6, "{v:?}");
    let on = volume(&g, &square(2.0, 2.0, 12.0, 12.0), Against::Level(0.0)).unwrap();
    assert!(on.off_area.abs() < 1e-9, "a polygon wholly on the grid has none off it: {on:?}");
    let pile = stockpile(&g, &square(10.0, 10.0, 30.0, 30.0)).unwrap();
    assert!((pile.off_area - 300.0).abs() < 1e-6, "{pile:?}");
    // The result says so.
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, g);
    draw(&mut s, json!([{ "id": "p", "name": "Big", "shape": { "kind": "polygon", "points": square(10.0, 10.0, 30.0, 30.0) } }]), &["p"]);
    s.run("analysis.volume", &json!({ "result": 1, "level": 0.0 })).unwrap();
    let r = results(&s).last().unwrap().clone();
    assert!(r["message"].as_str().unwrap().contains("300.0 m² off the grid, not counted"), "{}", r["message"]);
    let columns = r["tables"][0]["columns"].as_array().unwrap().clone();
    let at = columns.iter().position(|c| c == "Off the grid (m²)").expect("an off-the-grid column");
    assert_eq!(r["tables"][0]["rows"][0][at], "300.00");
}

#[test]
fn sections_put_the_right_side_positive() {
    // Ground rising to the east; a line heading north: east is its right.
    let g = plane(20, |x, _| x);
    let found = sections(&g, &[[10.0, 2.0, 0.0], [10.0, 18.0, 0.0]], 8.0, 4.0, 0.5).unwrap();
    let first = &found[0].1;
    let (start, end) = (first.line[0], *first.line.last().unwrap());
    assert!((start[0] + 2.0).abs() < 1e-9 && (start[1] - 8.0).abs() < 1e-4, "left, 2 m west: {start:?}");
    assert!((end[0] - 2.0).abs() < 1e-9 && (end[1] - 12.0).abs() < 1e-4, "right, 2 m east: {end:?}");
    assert_eq!(first.x, "Offset, right +");
}

#[test]
fn sections_past_sixty_four_survive_a_reload() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, plane(120, |x, y| x * 0.01 + y * 0.02));
    draw(&mut s, json!([{ "id": "road", "name": "Road", "shape": { "kind": "polyline", "points": [[5.0, 50.0, 0.0], [105.0, 50.0, 0.0]] } }]), &["road"]);
    s.run("analysis.sections", &json!({ "result": 1, "every": 1.0, "width": 10.0 })).unwrap();
    let made = results(&s).last().unwrap()["charts"].as_array().unwrap().len();
    assert_eq!(made, 101);
    let mut again = Session::new();
    again.project_load(&s.project_json(), false).unwrap();
    assert_eq!(results(&again).last().unwrap()["charts"].as_array().unwrap().len(), 101);
}

#[test]
fn derived_grids_say_their_units_and_lie_on_their_dtm() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, plane(40, |x, y| 300.0 + 0.3 * x + 0.2 * y));
    s.run("analysis.slope", &json!({ "result": 1 })).unwrap();
    s.run("layout.show_results", &Value::Null).ok();
    let said = all_texts(&s, "results");
    let slope_line = said.iter().find(|t| t.starts_with("Slope: 40 × 40 cells")).expect("the slope grid's line");
    assert!(slope_line.ends_with('°'), "{slope_line}");
    let flow_free = said.iter().find(|t| t.starts_with("Aspect: 40 × 40 cells")).expect("the aspect grid's line");
    assert!(flow_free.ends_with('°'), "{flow_free}");
    // Shown, the slope lies on the DTM it came from, coloured by its degrees.
    s.run("analysis.show", &json!({ "result": 2, "grid": 0 })).unwrap();
    let (mesh, _) = s.surface_draw().expect("drawn over its DTM");
    let top = mesh.pos.iter().map(|p| f64::from(p[2])).fold(0.0, f64::max) + mesh.base[2];
    assert!(mesh.base[2] > 299.0 && top < 321.0, "at the ground's heights: {} to {top}", mesh.base[2]);
    assert!(all_texts(&s, "results").iter().any(|t| t.starts_with("Coloured by Slope")), "{:?}", all_texts(&s, "results"));
    // Without its DTM it cannot be drawn: said, not drawn at its degrees.
    s.run("analysis.hide", &Value::Null).unwrap();
    s.run("analysis.remove", &json!({ "result": 1 })).unwrap();
    let no = s.run("analysis.show", &json!({ "result": 2, "grid": 0 })).unwrap_err();
    assert!(no.contains("DTM"), "{no}");
}

#[test]
fn a_volume_can_be_measured_against_another_surface_from_the_panel() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, plane(20, |_, _| 5.0));
    dtm(&mut s, a, plane(20, |_, _| 4.0));
    draw(&mut s, json!([{ "id": "p", "name": "Pad", "shape": { "kind": "polygon", "points": square(2.0, 2.0, 8.0, 8.0) } }]), &["p"]);
    s.run("survey.block", &json!({ "block": "engineering" })).unwrap();
    s.run("survey.grid", &json!({ "result": 1, "grid": 0 })).unwrap();
    s.run("survey.second", &json!({ "result": 2, "grid": 0 })).unwrap();
    s.run("survey.set", &json!({ "key": "volume.surface", "value": true })).unwrap();
    let run = button(&panel(&s, "survey"), "Measure volume").expect("ready against the second surface");
    assert_eq!(run["args"]["against"], json!({ "result": 2, "grid": 0 }));
    assert!(run["args"].get("level").is_none());
    s.run(run["id"].as_str().unwrap(), &run["args"]).unwrap();
    let message = results(&s).last().unwrap()["message"].as_str().unwrap().to_string();
    assert!(message.contains("cut 36.00 m³"), "{message}");
}

#[test]
fn huge_coordinates_neither_wrap_nor_freeze() {
    let g = plane(20, |_, _| 1.0);
    // A corner far beyond any grid: measured over the grid, the rest said to be off it.
    let v = volume(&g, &[[1.0, 1.0, 0.0], [1e20, 1.0, 0.0], [1.0, 1e20, 0.0]], Against::Level(0.0)).unwrap();
    assert!(v.area > 150.0, "{v:?}");
    assert!(v.off_area > 1e30, "{v:?}");
    // Sections every 10 cm along 1e20 m: refused, not wrapped round.
    let no = sections(&g, &[[0.0, 5.0, 0.0], [1e20, 5.0, 0.0]], 0.1, 4.0, 0.5).unwrap_err();
    assert!(no.contains("at most 200"), "{no}");
    // At most 200 sections, the end one counted.
    assert!(sections(&g, &[[0.0, 5.0, 0.0], [199.5, 5.0, 0.0]], 1.0, 4.0, 0.5).unwrap_err().contains("at most 200"));
    let line = [[0.5, 5.0, 0.0], [19.5, 5.0, 0.0]];
    assert_eq!(sections(&g, &line, 0.1, 4.0, 0.5).unwrap().len(), 191);
}

#[test]
fn a_profile_message_gives_the_line_length() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, plane(20, |_, _| 1.0));
    draw(&mut s, json!([{ "id": "road", "name": "Road", "shape": { "kind": "polyline", "points": [[1.0, 5.0, 0.0], [80.0, 5.0, 0.0]] } }]), &["road"]);
    s.run("analysis.profile", &json!({ "result": 1 })).unwrap();
    let message = results(&s).last().unwrap()["message"].as_str().unwrap().to_string();
    assert!(message.starts_with("Profile along Road: 79.00 m"), "{message}");
}

#[test]
fn result_charts_carry_their_axes_and_a_table() {
    let mut s = Session::new();
    let a = cloud(&mut s, "a.las");
    dtm(&mut s, a, plane(40, |x, _| x * 0.1));
    draw(&mut s, json!([{ "id": "road", "name": "Road", "shape": { "kind": "polyline", "points": [[5.0, 20.0, 0.0], [35.0, 20.0, 0.0]] } }]), &["road"]);
    s.run("analysis.sections", &json!({ "result": 1, "every": 10.0, "width": 8.0 })).unwrap();
    let mut plots = Vec::new();
    find_w(&panel(&s, "results"), "plot", &mut plots);
    let section = plots.iter().find(|p| p["label"].as_str().is_some_and(|l| l.starts_with("Section at"))).expect("a section's chart");
    assert_eq!(section["x_label"], "Offset, right +");
    assert!(!section["marks"].as_array().unwrap().is_empty(), "rows for its table");
}
