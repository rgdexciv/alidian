//! Georeferencing: control points marked in the cloud, paired with typed or
//! pasted coordinates, solved as a similarity (turn, shift and scale) with a
//! residual for each point, and applied as a move.

mod draw_common;
use alidian_core::analysis::georef::solve;
use alidian_core::session::Session;
use draw_common::{at, click, key, open};
use glam::{DMat4, DQuat, DVec3};
use serde_json::{json, Value};

/// A local scan put into a projected grid: turned 32°, tilted a little and
/// scaled by 1.0004.
fn known() -> DMat4 {
    let turn = DQuat::from_euler(glam::EulerRot::ZYX, 32f64.to_radians(), 0.2f64.to_radians(), -0.1f64.to_radians());
    DMat4::from_scale_rotation_translation(DVec3::splat(1.0004), turn, DVec3::new(512_345.678, 4_649_876.543, 102.25))
}

fn local() -> Vec<[f64; 3]> {
    vec![[0.0, 0.0, 0.0], [48.2, 3.1, 0.4], [51.0, 39.7, 2.2], [-2.5, 44.0, 1.1], [20.3, 18.8, 6.5]]
}

#[test]
fn a_known_similarity_is_solved_with_residuals() {
    let m = known();
    let mut pairs: Vec<([f64; 3], [f64; 3])> = local().iter().map(|a| (*a, m.transform_point3(DVec3::from_array(*a)).to_array())).collect();
    let exact = solve(&pairs, true).unwrap();
    let found = DMat4::from_cols_array(&exact.transform);
    for a in local() {
        let d = found.transform_point3(DVec3::from_array(a)) - m.transform_point3(DVec3::from_array(a));
        assert!(d.length() < 1e-6, "{d}");
    }
    assert!((exact.scale - 1.0004).abs() < 1e-9, "{}", exact.scale);
    assert!(exact.rms < 1e-6);
    assert_eq!(exact.residuals.len(), 5);
    // One target typed 3 cm off: its residual stands out.
    pairs[2].1[0] += 0.03;
    let off = solve(&pairs, true).unwrap();
    let worst = off.residuals.iter().enumerate().max_by(|a, b| a.1[3].total_cmp(&b.1[3])).unwrap().0;
    assert_eq!(worst, 2);
    assert!(off.rms > 0.005 && off.rms < 0.03, "{}", off.rms);
    // Without scale the fit only turns and shifts.
    assert_eq!(solve(&pairs, false).unwrap().scale, 1.0);
}

#[test]
fn collinear_points_are_refused() {
    let line: Vec<([f64; 3], [f64; 3])> = (0..4)
        .map(|i| {
            let a = [f64::from(i) * 10.0, f64::from(i) * 5.0, 0.0];
            (a, [a[0] + 100.0, a[1] + 200.0, a[2]])
        })
        .collect();
    assert!(solve(&line, true).unwrap_err().contains("line"));
    assert!(solve(&line[..2], true).unwrap_err().contains("three"));
    let bad = vec![([0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0]); 3];
    assert!(solve(&bad, true).is_err());
}

fn controls(s: &Session) -> Vec<Value> {
    let v: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    v["controls"].as_array().cloned().unwrap_or_default()
}

/// Mark a place of the yard with the point tool.
fn mark(s: &mut Session, x: f64, y: f64) {
    s.run("measure.point", &Value::Null).unwrap();
    click(s, at(x, y, 0.0));
    key(s, "Escape");
}

#[test]
fn control_points_are_marked_typed_and_solved_into_a_move() {
    let mut s = open();
    let target = |x: f64, y: f64| known().transform_point3(DVec3::new(x, y, 0.0)).to_array();
    let no = s.run("georef.add", &json!({ "x": 1.0, "y": 2.0, "z": 3.0 })).unwrap_err();
    assert!(no.contains("Point tool"), "{no}");
    for (x, y) in [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)] {
        mark(&mut s, x, y);
        let t = target(x, y);
        s.run("georef.add", &json!({ "x": t[0], "y": t[1], "z": t[2] })).unwrap();
    }
    // A marked point is paired once.
    assert!(s.run("georef.add", &json!({ "x": 1.0, "y": 2.0, "z": 3.0 })).unwrap_err().contains("Point tool"));
    // Pasted coordinates wait for their point.
    let t = target(0.0, 20.0);
    s.run("georef.paste", &json!({ "text": format!("name,E,N,H\nP4,{},{},{}\n", t[0], t[1], t[2]) })).unwrap();
    let list = controls(&s);
    assert_eq!(list.len(), 4);
    assert_eq!(list[3]["name"], "P4");
    assert!(list[3]["source"].is_null());
    mark(&mut s, 0.0, 20.0);
    s.run("georef.pick", &json!({ "id": list[3]["id"] })).unwrap();
    s.run("georef.solve", &json!({})).unwrap();
    let results: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    let result = results["results"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(result["title"], "Georeference");
    assert!(result["message"].as_str().unwrap().contains("RMS"), "{}", result["message"]);
    assert_eq!(result["tables"][0]["rows"].as_array().unwrap().len(), 4, "a residual for each point");
    // The marks were made in world coordinates of the yard, whose corner is
    // the local origin: the solved move takes the corner to the known place.
    let found = DMat4::from_cols_array(&serde_json::from_value::<[f64; 16]>(result["transform"].clone()).unwrap());
    let corner = found.transform_point3(DVec3::from_array(at(0.0, 0.0, 0.0)));
    assert!((corner - DVec3::from_array(target(0.0, 0.0))).length() < 0.01, "{corner}");
    // Left out of the solve, a point still shows its residual.
    s.run("georef.toggle", &json!({ "id": list[3]["id"] })).unwrap();
    assert_eq!(controls(&s)[3]["on"], false);
    s.run("analysis.apply", &json!({ "result": result["id"] })).unwrap();
    let queued = s.take_analyses();
    assert!(queued[0].2.contains("\"move\""), "{}", queued[0].2);
    s.run("georef.remove", &json!({ "id": list[0]["id"] })).unwrap();
    assert_eq!(controls(&s).len(), 3);
    s.run("georef.clear", &Value::Null).unwrap();
    assert!(controls(&s).is_empty());
}

#[test]
fn control_points_are_kept_in_the_project_with_their_marks() {
    let mut s = open();
    for (x, y) in [(0.0, 0.0), (20.0, 0.0), (20.0, 20.0)] {
        mark(&mut s, x, y);
        s.run("georef.add", &json!({ "x": 500.0 + x, "y": 900.0 + y, "z": 10.0, "name": format!("CP {x} {y}") })).unwrap();
    }
    let saved = s.project_json();
    let mut again = open();
    again.project_load(&saved, false).unwrap();
    assert_eq!(controls(&again), controls(&s));
    // Each mark is still paired: none is free to pair again.
    assert!(again.run("georef.add", &json!({ "x": 1.0, "y": 2.0, "z": 3.0 })).unwrap_err().contains("Point tool"));
    again.run("georef.solve", &json!({})).unwrap();
}
