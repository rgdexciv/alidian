//! Attribute forms: values checked against their fields.

use alidian_core::annotate::{AttrKind, AttrSpec, Taxonomy};
use serde_json::json;

fn field(kind: AttrKind) -> AttrSpec {
    AttrSpec { key: "f".into(), name: "Field".into(), kind, required: false, default: None, per_frame: false }
}

#[test]
fn values_are_checked_against_their_kind() {
    let t = Taxonomy::driving();
    let occluded = t.find("car").unwrap().attrs.iter().find(|a| a.key == "occluded").unwrap().clone();
    assert_eq!(occluded.check(&json!("Partly")), Ok(json!("Partly")));
    let refused = occluded.check(&json!("Sideways")).unwrap_err();
    assert!(refused.contains("Sideways") && refused.contains("Occluded"), "{refused}");

    let speed = field(AttrKind::Number { min: Some(0.0), max: Some(70.0), unit: "m/s".into() });
    assert_eq!(speed.check(&json!(12.5)), Ok(json!(12.5)));
    assert!(speed.check(&json!(90)).unwrap_err().contains("70"));
    assert!(speed.check(&json!("fast")).is_err());

    let note = field(AttrKind::Text);
    assert_eq!(note.check(&json!("  parked badly ")), Ok(json!("parked badly")));
    assert!(note.check(&json!("x".repeat(501))).is_err());

    let flag = field(AttrKind::Flag);
    assert_eq!(flag.check(&json!(true)), Ok(json!(true)));
    assert!(flag.check(&json!("yes")).is_err());

    // Nothing clears a value, whatever the kind.
    for spec in [&occluded, &speed, &note, &flag] {
        assert_eq!(spec.check(&serde_json::Value::Null), Ok(serde_json::Value::Null));
    }
}

// --- forms on labelled objects ----------------------------------------------------

mod draw_common;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::Value;

fn car(s: &mut Session, x: f64) {
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    key(s, "b");
    for p in [at(x, 4.0, 0.0), at(x + 4.0, 4.0, 0.0), at(x + 4.0, 6.0, 0.0)] {
        click(s, p);
    }
}

#[test]
fn a_form_follows_the_class() {
    let mut s = open();
    car(&mut s, 2.0);
    let form = panel(&s, "attributes");
    assert_eq!(widget(&form, "Occluded *").expect("a required choice")["w"], "select");
    assert_eq!(widget(&form, "Parked").expect("a flag")["w"], "check");
    // The defaults came with the label.
    assert_eq!((objects(&s)[0]["attrs"]["occluded"].as_str(), objects(&s)[0]["attrs"]["parked"].as_bool()), (Some("None"), Some(false)));
    s.run("label.pick", &json!({ "id": "lane_line" })).unwrap();
    draw_line(&mut s, &[at(2.0, 12.0, 0.0), at(14.0, 12.0, 0.0)]);
    let form = panel(&s, "attributes");
    assert!(widget(&form, "Type *").is_some() && widget(&form, "Colour").is_some() && widget(&form, "Occluded *").is_none());
}

#[test]
fn one_step_sets_a_value_on_every_selected_object() {
    let mut s = open();
    car(&mut s, 2.0);
    car(&mut s, 10.0);
    ctrl(&mut s, "a");
    let occluded = widget(&panel(&s, "attributes"), "Occluded *").unwrap();
    press(&mut s, &occluded, Some(json!("Partly"))).unwrap();
    assert!(objects(&s).iter().all(|o| o["attrs"]["occluded"] == "Partly"));
    assert_eq!(steps(&s).last().map(String::as_str), Some("Set Occluded"));
    assert!(s.run("attr.set", &json!({ "key": "occluded", "value": "Sideways" })).is_err());
    assert_eq!(steps(&s).last().map(String::as_str), Some("Set Occluded"));
    ctrl(&mut s, "z");
    assert!(objects(&s).iter().all(|o| o["attrs"]["occluded"] == "None"));
}

#[test]
fn mixed_values_show_as_several() {
    let mut s = open();
    car(&mut s, 2.0);
    s.run("attr.set", &json!({ "key": "occluded", "value": "Mostly" })).unwrap();
    car(&mut s, 10.0);
    ctrl(&mut s, "a");
    let occluded = widget(&panel(&s, "attributes"), "Occluded *").unwrap();
    assert_eq!(occluded["value"], "");
    assert!(occluded["options"].as_array().unwrap().iter().any(|o| o == "(several)"));
}

#[test]
fn per_frame_values_belong_to_the_frame() {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s.recording_open("drive", "KITTI drive", vec![0.0, 0.1, 0.2], (0..3).map(|i| [f64::from(i), 0.0, 0.0]).collect(), true);
    for _ in 0..5 {
        s.update(W / H, H);
        for i in s.frames_wanted() {
            let pos = (0..400).map(|k| [f64::from(k % 20) * 0.5, f64::from(k / 20) * 0.5, 0.0]).collect();
            s.frame_ready(i as usize, alidian_core::octree::build(&mut alidian_core::io::MemSource::new(pos), &alidian_core::octree::BuildOpts::default(), &mut |_| {}).unwrap().tree);
        }
    }
    s.run("view.fit", &Value::Null).unwrap();
    s.update(W / H, H);
    s.run("label.pick", &json!({ "id": "car" })).unwrap();
    key(&mut s, "b");
    for p in [[2.0, 2.0, 0.0], [6.0, 2.0, 0.0], [6.0, 4.0, 0.0]] {
        click(&mut s, p);
    }
    s.run("attr.set", &json!({ "key": "occluded", "value": "Mostly" })).unwrap();
    s.run("frame.next", &Value::Null).unwrap();
    s.update(W / H, H);
    s.run("draw.select", &json!({ "id": objects(&s)[0]["id"] })).unwrap();
    // On frame 1 the form shows the object's own value, not frame 0's.
    assert_eq!(widget(&panel(&s, "attributes"), "Occluded * (this frame)").unwrap()["value"], "None");
    s.run("attr.set", &json!({ "key": "occluded", "value": "Partly" })).unwrap();
    let o = &objects(&s)[0];
    assert_eq!((o["frame_attrs"]["0"]["occluded"].as_str(), o["frame_attrs"]["1"]["occluded"].as_str()), (Some("Mostly"), Some("Partly")));
    // Parked is the same on every frame.
    s.run("attr.set", &json!({ "key": "parked", "value": true })).unwrap();
    assert_eq!(objects(&s)[0]["attrs"]["parked"], true);
}

#[test]
fn a_removed_field_keeps_its_values() {
    let mut s = open();
    car(&mut s, 2.0);
    s.run("attr.set", &json!({ "key": "parked", "value": true })).unwrap();
    s.run("label.edit", &json!({ "id": "car" })).unwrap();
    s.run("attr.spec_delete", &json!({ "key": "parked" })).unwrap();
    assert_eq!(objects(&s)[0]["attrs"]["parked"], true, "the value stays with the object");
    let form = panel(&s, "attributes");
    assert!(widget(&form, "Parked").is_none());
    assert!(widget(&form, "Kept from an earlier form").is_some());
}

#[test]
fn a_form_is_edited_on_its_label() {
    let mut s = open();
    s.run("label.edit", &json!({ "id": "car" })).unwrap();
    s.run("attr.spec_add", &json!({ "kind": "number" })).unwrap();
    let labels: Value = serde_json::from_str(&s.snapshot("labels")).unwrap();
    let car = labels["classes"].as_array().unwrap().iter().find(|c| c["id"] == "car").unwrap().clone();
    let added = car["attrs"].as_array().unwrap().last().unwrap().clone();
    let key = added["key"].as_str().unwrap().to_string();
    s.run("attr.spec_set", &json!({ "key": key, "field": "name", "value": "Speed" })).unwrap();
    s.run("attr.spec_set", &json!({ "key": key, "field": "max", "value": 70 })).unwrap();
    s.run("attr.spec_set", &json!({ "key": key, "field": "unit", "value": "m/s" })).unwrap();
    car_and_speed(&mut s, &key);
}

fn car_and_speed(s: &mut Session, key: &str) {
    car(s, 2.0);
    assert!(s.run("attr.set", &json!({ "key": key, "value": 90 })).unwrap_err().contains("70"));
    s.run("attr.set", &json!({ "key": key, "value": 12.5 })).unwrap();
    assert_eq!(objects(s)[0]["attrs"][key], 12.5);
    assert!(widget(&panel(s, "attributes"), "Speed (m/s)").is_some());
}
