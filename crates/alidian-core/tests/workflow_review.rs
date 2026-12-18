//! Review and rework: comments pinned to an object or a place, a task
//! rejected with its issues and accepted once they are resolved.

mod draw_common;
use alidian_core::session::Session;
use draw_common::{at, click, key, objects, open};
use serde_json::{json, Value};

fn work(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("work")).unwrap()
}

fn comments(s: &Session) -> Vec<Value> {
    work(s)["comments"].as_array().cloned().unwrap_or_default()
}

fn hat(s: &mut Session, name: &str, role: &str) {
    s.run("who.set", &json!({ "name": name, "role": role })).unwrap();
}

fn act(s: &mut Session, action: &str) -> Result<Value, String> {
    s.run("task.act", &json!({ "action": action }))
}

/// One task over the yard with Ken's polygon in it, submitted and in review by Mia.
fn in_review() -> Session {
    let mut s = open();
    hat(&mut s, "Ana", "lead");
    s.run("task.split_area", &json!({ "columns": 1, "rows": 1 })).unwrap();
    let task = work(&s)["tasks"][0]["id"].clone();
    s.run("task.open", &json!({ "id": task })).unwrap();
    hat(&mut s, "Ken", "annotator");
    act(&mut s, "start").unwrap();
    s.run("draw.polygon", &Value::Null).unwrap();
    for [x, y] in [[1.0, 1.0], [4.0, 1.0], [4.0, 4.0], [1.0, 4.0]] {
        click(&mut s, at(x, y, 0.0));
    }
    s.run("draw.finish", &Value::Null).unwrap();
    act(&mut s, "submit").unwrap();
    hat(&mut s, "Mia", "reviewer");
    act(&mut s, "review").unwrap();
    s
}

fn the_polygon(s: &Session) -> Value {
    objects(s)[0]["id"].clone()
}

#[test]
fn a_comment_pins_to_the_selection_or_the_marked_place() {
    let mut s = in_review();
    let id = the_polygon(&s);
    s.run("draw.select", &json!({ "id": id })).unwrap();
    s.run("review.comment", &json!({ "kind": "geometry", "text": "  The north corner is off.  " })).unwrap();
    let c = comments(&s)[0].clone();
    assert_eq!((c["object"].clone(), c["kind"].clone(), c["text"].clone(), c["author"].clone()), (id, json!("geometry"), json!("The north corner is off."), json!("Mia")));
    // With nothing chosen, the place marked with the point tool.
    s.run("draw.select_none", &Value::Null).unwrap();
    assert!(s.run("review.comment", &json!({ "kind": "missing_label", "text": "A sign here" })).unwrap_err().contains("mark a place"));
    s.run("measure.point", &Value::Null).unwrap();
    click(&mut s, at(10.0, 12.0, 0.0));
    key(&mut s, "Escape");
    s.run("review.comment", &json!({ "kind": "missing_label", "text": "A sign here" })).unwrap();
    let place = comments(&s)[1]["place"].clone();
    assert!((place[0].as_f64().unwrap() - at(10.0, 12.0, 0.0)[0]).abs() < 0.6, "{place}");
    assert!(s.run("review.comment", &json!({ "kind": "other", "text": "   " })).unwrap_err().contains("Write"));
}

#[test]
fn reject_needs_issues_and_accept_needs_them_resolved() {
    let mut s = in_review();
    assert!(act(&mut s, "reject").unwrap_err().contains("issues"));
    s.run("draw.select", &json!({ "id": the_polygon(&s) })).unwrap();
    s.run("review.comment", &json!({ "kind": "geometry", "text": "Follow the kerb" })).unwrap();
    assert!(act(&mut s, "accept").unwrap_err().contains("1 issue"));
    act(&mut s, "reject").unwrap();
    assert_eq!(work(&s)["tasks"][0]["state"], "rework");
    assert_eq!(work(&s)["tasks"][0]["rejects"], 1);
}

#[test]
fn rework_resolves_issues_one_by_one() {
    let mut s = in_review();
    s.run("draw.select", &json!({ "id": the_polygon(&s) })).unwrap();
    s.run("review.comment", &json!({ "kind": "geometry", "text": "Follow the kerb" })).unwrap();
    s.run("review.comment", &json!({ "kind": "attributes", "text": "Wrong direction" })).unwrap();
    act(&mut s, "reject").unwrap();
    hat(&mut s, "Ken", "annotator");
    act(&mut s, "start").unwrap();
    assert_eq!(work(&s)["tasks"][0]["reworks"], 1);
    let first = comments(&s)[0]["id"].clone();
    s.run("review.resolve", &json!({ "id": first })).unwrap();
    assert_eq!(comments(&s)[0]["resolved"][0], "Ken");
    let panels = serde_json::to_value(s.panels()).unwrap();
    let review = panels.as_array().unwrap().iter().find(|p| p["id"] == "review").unwrap();
    assert_eq!(review["title"], "Review (1)");
    // Only an annotator or the Lead resolves; only a reviewer or the Lead reopens.
    assert!(s.run("review.reopen", &json!({ "id": first })).unwrap_err().contains("Reviewer"));
    let second = comments(&s)[1]["id"].clone();
    s.run("review.resolve", &json!({ "id": second })).unwrap();
    act(&mut s, "submit").unwrap();
    hat(&mut s, "Mia", "reviewer");
    assert!(s.run("review.resolve", &json!({ "id": second })).unwrap_err().contains("Annotator"));
    s.run("review.reopen", &json!({ "id": second })).unwrap();
    act(&mut s, "review").unwrap();
    assert!(act(&mut s, "accept").is_err(), "one issue is open again");
    s.run("review.delete", &json!({ "id": second })).unwrap();
    act(&mut s, "accept").unwrap();
    assert_eq!(work(&s)["tasks"][0]["state"], "accepted");
}

#[test]
fn comments_round_trip_and_go_to_their_object() {
    let mut s = in_review();
    let id = the_polygon(&s);
    s.run("draw.select", &json!({ "id": id })).unwrap();
    s.run("review.comment", &json!({ "kind": "geometry", "text": "Check this" })).unwrap();
    let mut t = open();
    t.project_load(&s.project_json(), false).unwrap();
    assert_eq!(work(&t)["comments"], work(&s)["comments"]);
    let c = comments(&s)[0]["id"].clone();
    s.run("view.top", &Value::Null).unwrap();
    s.camera.target = glam::Vec3::new(500.0, 500.0, 0.0);
    s.run("review.go", &json!({ "id": c })).unwrap();
    let x = f64::from(s.camera.target.x) + s.origin()[0];
    assert!((x - at(2.5, 0.0, 0.0)[0]).abs() < 0.5, "the view went to x = {x}");
}
