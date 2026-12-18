//! Arcs through three clicks and curves through many, drawn in the view.

mod draw_common;
use alidian_core::keymap::SHIFT;
use draw_common::*;
use serde_json::{json, Value};

fn vertices(o: &Value) -> Vec<[f64; 3]> {
    (0..o["corners"].as_u64().unwrap() as usize).map(|i| corner(o, i)).collect()
}

fn draw_arc(s: &mut alidian_core::session::Session) {
    key(s, "r");
    // A half circle of radius 8 m around (10, 10).
    for p in [at(2.0, 10.0, 0.0), at(10.0, 18.0, 0.0), at(18.0, 10.0, 0.0)] {
        click(s, p);
    }
}

#[test]
fn an_arc_drawn_with_three_clicks_passes_through_them() {
    let mut s = open();
    draw_arc(&mut s);
    let all = objects(&s);
    assert_eq!(all.len(), 1, "{}", message(&s));
    assert_eq!((all[0]["kind"].as_str(), all[0]["name"].as_str()), (Some("line"), Some("Arc 1")));
    assert_eq!(steps(&s), ["Draw arc"]);
    let v = vertices(&all[0]);
    assert!(near(v[0], at(2.0, 10.0, 0.0), 1e-6) && near(v[v.len() - 1], at(18.0, 10.0, 0.0), 1e-6));
    // Every vertex lies on the circle, and the middle click is one of them.
    for p in &v {
        let r = ((p[0] - CORNER[0] - 10.0).powi(2) + (p[1] - CORNER[1] - 10.0).powi(2)).sqrt();
        assert!((r - 8.0).abs() < 1e-6, "{r}");
    }
    let top = at(10.0, 18.0, 0.0);
    assert!(v.iter().any(|p| near(*p, top, 1e-6)), "the middle click is a vertex");
}

#[test]
fn a_finer_tolerance_gives_more_vertices() {
    let mut s = open();
    draw_arc(&mut s);
    let coarse = objects(&s)[0]["corners"].as_u64().unwrap();
    key(&mut s, "r");
    let accuracy = widget(&panel(&s, "draw"), "Curve accuracy (m)").expect("an accuracy field while drawing arcs");
    press(&mut s, &accuracy, Some(json!(0.005))).unwrap();
    assert_eq!(s.settings().draw.curve_tolerance, 0.005);
    for p in [at(2.0, 10.0, 0.0), at(10.0, 18.0, 0.0), at(18.0, 10.0, 0.0)] {
        click(&mut s, p);
    }
    let fine = objects(&s)[1]["corners"].as_u64().unwrap();
    assert!(fine > coarse * 2, "{fine} vs {coarse}");
    assert_eq!(objects(&s)[1]["name"], "Arc 2");
}

#[test]
fn three_points_on_a_line_are_refused() {
    let mut s = open();
    key(&mut s, "r");
    for p in [at(2.0, 4.0, 0.0), at(8.0, 4.0, 0.0), at(14.0, 4.0, 0.0)] {
        click(&mut s, p);
    }
    assert!(objects(&s).is_empty());
    assert!(message(&s).contains("one line"), "{}", message(&s));
    assert_eq!(draw(&s)["draft"], 0);
}

#[test]
fn a_spline_passes_through_every_clicked_point() {
    let mut s = open();
    assert!(key_with(&mut s, "R", SHIFT));
    assert_eq!(draw(&s)["tool"], "Curve");
    let clicks = [at(2.0, 2.0, 0.0), at(6.0, 9.0, 0.0), at(11.0, 4.0, 0.0), at(17.0, 12.0, 0.0)];
    for p in clicks {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    let all = objects(&s);
    assert_eq!((all[0]["name"].as_str(), steps(&s)), (Some("Curve 1"), vec!["Draw curve".to_string()]));
    let v = vertices(&all[0]);
    assert!(v.len() > clicks.len() * 3, "the curve is sampled between the clicks");
    for c in clicks {
        assert!(v.iter().any(|p| near(*p, c, 1e-6)), "{c:?} is on the curve");
    }
}
