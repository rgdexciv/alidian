//! What the Workflow review found: merges that must not undo review work,
//! packages that keep to their task, ownership of painted points, accepted
//! tasks closed to edits, and metrics that stay quick on big projects.

mod draw_common;
use alidian_core::keymap::ALT;
use alidian_core::session::Session;
use draw_common::{at, drag_world, key, key_with, objects, open, steps};
use serde_json::{json, Value};
use std::time::Instant;

fn work(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("work")).unwrap()
}

fn task_ids(s: &Session) -> Vec<String> {
    work(s)["tasks"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect()
}

fn polygon(s: &mut Session, x: f64, y: f64) -> Result<(), String> {
    s.run("draw.polygon", &Value::Null)?;
    for [dx, dy] in [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]] {
        draw_common::click(s, at(x + dx, y + dy, 0.0));
    }
    let done = s.run("draw.finish", &Value::Null);
    if done.is_err() {
        key(s, "Escape");
    }
    done.map(|_| ())
}

fn seed_for(name: &str) -> u32 {
    name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
}

fn hat(s: &mut Session, name: &str, role: &str) {
    s.run("who.set", &json!({ "name": name, "role": role })).unwrap();
}

fn act(s: &mut Session, action: &str) -> Result<Value, String> {
    s.run("task.act", &json!({ "action": action }))
}

/// The Lead's main file: the yard split in two.
fn master() -> (Session, Vec<String>) {
    let mut s = open();
    hat(&mut s, "Ana", "lead");
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let tasks = task_ids(&s);
    (s, tasks)
}

fn annotator(package: &str, name: &str) -> Session {
    let mut s = open();
    s.seed(seed_for(name), 1);
    s.project_load(package, true).unwrap();
    hat(&mut s, name, "annotator");
    s
}

fn state(s: &Session, task: usize) -> String {
    work(s)["tasks"][task]["state"].as_str().unwrap().to_string()
}

#[test]
fn a_copy_merged_again_after_review_changes_nothing() {
    let (mut lead, tasks) = master();
    let mut ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    act(&mut ken, "start").unwrap();
    polygon(&mut ken, 4.0, 10.0).unwrap();
    act(&mut ken, "submit").unwrap();
    let back = ken.project_json();
    lead.merge_packages(&[back.clone()]).unwrap();
    // Mia reviews in the main file and rejects with an issue.
    lead.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    hat(&mut lead, "Mia", "reviewer");
    act(&mut lead, "review").unwrap();
    lead.run("draw.select", &json!({ "id": objects(&lead)[0]["id"] })).unwrap();
    lead.run("review.comment", &json!({ "kind": "geometry", "text": "Follow the kerb" })).unwrap();
    act(&mut lead, "reject").unwrap();
    hat(&mut lead, "Ana", "lead");
    lead.run("task.close", &Value::Null).unwrap();
    let no = lead.merge_packages(&[back]).unwrap_err();
    assert!(no.contains("already merged"), "{no}");
    assert_eq!(state(&lead, 0), "rework");
    assert_eq!(work(&lead)["comments"].as_array().unwrap().len(), 1);
}

#[test]
fn a_second_copy_in_a_later_merge_is_not_merged_over_the_first() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    let mut ken = annotator(&package, "Ken");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    let mut mia = annotator(&package, "Mia");
    polygon(&mut mia, 4.0, 14.0).unwrap();
    polygon(&mut mia, 1.0, 14.0).unwrap();
    lead.merge_packages(&[ken.project_json()]).unwrap();
    let after_ken = objects(&lead);
    assert!(lead.merge_packages(&[mia.project_json()]).unwrap_err().contains("already merged"));
    assert_eq!(objects(&lead), after_ken);
}

#[test]
fn comments_written_while_a_task_is_out_survive_its_merge() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    lead.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    lead.run("measure.point", &Value::Null).unwrap();
    draw_common::click(&mut lead, at(3.0, 3.0, 0.0));
    key(&mut lead, "Escape");
    lead.run("review.comment", &json!({ "kind": "missing_label", "text": "A sign here" })).unwrap();
    lead.run("task.close", &Value::Null).unwrap();
    let mut ken = annotator(&package, "Ken");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    lead.merge_packages(&[ken.project_json()]).unwrap();
    let texts: Vec<String> = work(&lead)["comments"].as_array().unwrap().iter().map(|c| c["text"].as_str().unwrap().to_string()).collect();
    assert_eq!(texts, ["A sign here"]);
}

#[test]
fn a_package_keeps_to_its_task_and_says_what_was_left_out() {
    let (mut lead, tasks) = master();
    let mut ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    assert!(ken.run("task.open", &json!({ "id": tasks[1] })).unwrap_err().contains("package"));
    assert!(ken.run("task.close", &Value::Null).unwrap_err().contains("package"));
    assert_eq!(work(&ken)["open"], tasks[0]);
    // Review is the main file's.
    hat(&mut ken, "Ken", "reviewer");
    assert!(act(&mut ken, "review").unwrap_err().contains("main file"));
}

#[test]
fn a_returned_package_is_not_opened_over_its_main_file() {
    let (mut lead, tasks) = master();
    polygon(&mut lead, 14.0, 1.0).unwrap();
    let ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    let before = objects(&lead);
    let no = lead.project_load(&ken.project_json(), true).unwrap_err();
    assert!(no.contains("Merge returned packages"), "{no}");
    assert_eq!(objects(&lead), before);
}

#[test]
fn opening_a_project_is_undone_whatever_task_is_open() {
    let (mut lead, tasks) = master();
    // A package from another main file opens on its task; undoing the open brings this file back.
    let mut elsewhere = open();
    elsewhere.seed(seed_for("another lead"), 2);
    hat(&mut elsewhere, "Bo", "lead");
    elsewhere.run("task.split_area", &json!({ "columns": 1, "rows": 1 })).unwrap();
    let theirs = task_ids(&elsewhere)[0].clone();
    let package = elsewhere.package_json(&theirs).unwrap();
    lead.project_load(&package, true).unwrap();
    assert_eq!(work(&lead)["open"], theirs);
    lead.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(task_ids(&lead), tasks);
}

#[test]
fn painted_points_of_a_task_are_its_own() {
    let (mut lead, tasks) = master();
    lead.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    lead.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut lead, "k", ALT);
    drag_world(&mut lead, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    let mine = 3 * 21 + 3;
    assert_eq!(lead.painted_class(0, mine).as_deref(), Some("ground"));
    // With no task open, a clearing stroke leaves the task's points.
    lead.run("task.close", &Value::Null).unwrap();
    // No label for the painting tool in hand: a stroke clears.
    lead.run("label.key_0", &Value::Null).unwrap();
    drag_world(&mut lead, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    assert_eq!(lead.painted_class(0, mine).as_deref(), Some("ground"), "the task's points are its own");
}

#[test]
fn an_accepted_task_takes_no_edits() {
    let (mut lead, tasks) = master();
    lead.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    for a in ["start", "submit", "review", "accept"] {
        act(&mut lead, a).unwrap();
    }
    let no = polygon(&mut lead, 1.0, 1.0).unwrap_err();
    assert!(no.contains("accepted") && no.contains("Reopen"), "{no}");
}

#[test]
fn accepting_all_proposals_keeps_those_outside_the_task() {
    // Ground every quarter metre, and two blocks standing on it, one in each half.
    let mut points: Vec<[f64; 3]> = (0..80).flat_map(|i| (0..80).map(move |j| at(f64::from(i) * 0.25, f64::from(j) * 0.25, 0.0))).collect();
    for (x, y) in [(3.0, 10.0), (16.0, 10.0)] {
        for a in 0..=20 {
            for b in 0..=9 {
                for h in 1..=7 {
                    points.push(at(x + f64::from(a) * 0.2, y + f64::from(b) * 0.2, f64::from(h) * 0.2));
                }
            }
        }
    }
    let mut s2 = draw_common::open_points(points);
    hat(&mut s2, "Ana", "lead");
    s2.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    s2.run("task.open", &json!({ "id": task_ids(&s2)[0] })).unwrap();
    s2.run("prelabel.run", &Value::Null).unwrap();
    let proposals = |s: &Session| serde_json::from_str::<Value>(&s.snapshot("labels")).unwrap()["proposals"].as_array().map_or(0, Vec::len);
    assert_eq!(proposals(&s2), 2);
    s2.run("prelabel.accept_all", &Value::Null).unwrap();
    assert_eq!(objects(&s2).len(), 1, "the one in the task's area");
    assert_eq!(proposals(&s2), 1, "the other stays proposed");
}

#[test]
fn going_back_through_history_is_logged() {
    let (mut lead, _) = master();
    polygon(&mut lead, 14.0, 1.0).unwrap();
    polygon(&mut lead, 14.0, 6.0).unwrap();
    let before = work(&lead)["log_count"].as_u64().unwrap();
    lead.run("edit.undo_to", &json!({ "step": 0 })).unwrap();
    assert!(work(&lead)["log_count"].as_u64().unwrap() > before);
    assert!(steps(&lead).len() >= 2);
}

#[test]
fn a_package_does_not_set_a_scans_size() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    let ken = annotator(&package, "Ken");
    let mut v: Value = serde_json::from_str(&ken.project_json()).unwrap();
    let t = v["work"]["tasks"].as_array_mut().unwrap().iter_mut().find(|t| t["id"] == tasks[0]).unwrap();
    t["touched"] = json!({ "yard|471": [[0, 100]], "nowhere|5": [[0, 5]] });
    v["painted"] = json!({ "codes": ["ground"], "scans": { "yard|471": { "total": 3_000_000, "runs": [[100, 1], [2_999_900, 0]] }, "nowhere|5": { "total": 5, "runs": [[5, 1]] } } });
    lead.merge_packages(&[v.to_string()]).unwrap();
    let project: Value = serde_json::from_str(&lead.project_json()).unwrap();
    let scans = project["painted"]["scans"].as_object().cloned().unwrap_or_default();
    assert!(scans.get("yard|471").is_none_or(|s| s["total"] == 471), "{scans:?}");
    assert!(scans.get("nowhere|5").is_none(), "no points of a scan this file does not have");
}

#[test]
fn metrics_stay_quick_on_a_big_project() {
    let mut many = open();
    hat(&mut many, "Ana", "lead");
    many.run("task.split_area", &json!({ "columns": 10, "rows": 10 })).unwrap();
    let mut v: Value = serde_json::from_str(&many.project_json()).unwrap();
    let ids = task_ids(&many);
    let objects: Vec<Value> = (0..3000).map(|i| json!({ "id": format!("o{i}"), "name": format!("Line {i}"), "shape": { "kind": "polyline", "points": [[512000.0 + f64::from(i % 20), 4649000.0, 100.0], [512000.5 + f64::from(i % 20), 4649000.0, 100.0]] }, "task": ids[i as usize % ids.len()], "label": "lane_line" })).collect();
    v["objects"] = json!(objects);
    many.project_load(&v.to_string(), false).unwrap();
    let t = Instant::now();
    let csv = many.metrics_csv();
    let _ = many.panels();
    let took = t.elapsed().as_secs_f64();
    assert_eq!(csv.lines().count(), 102);
    assert!(took < 3.0, "metrics and panels took {took:.2} s");
    let w = work(&many);
    assert!(w["tasks"][0].get("touched").is_none(), "the topic leaves out the painted runs");
}

#[test]
fn labels_made_in_a_package_come_back_with_it() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    // Both make a label while the package is out.
    lead.run("label.class_add", &json!({ "geometry": "polygon" })).unwrap();
    let mut ken = annotator(&package, "Ken");
    ken.run("label.class_add", &json!({ "geometry": "polygon" })).unwrap();
    let kens: Value = serde_json::from_str(&ken.label_list().taxonomy.to_json()).unwrap();
    let new = kens["classes"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap().to_string();
    ken.run("label.pick", &json!({ "id": new })).unwrap();
    polygon(&mut ken, 4.0, 10.0).unwrap();
    let said = lead.merge_packages(&[ken.project_json()]).unwrap();
    assert!(said.contains("new label"), "{said}");
    assert!(lead.label_list().taxonomy.find(&new).is_some(), "Ken's label is here, under its own id");
    let leads: Value = serde_json::from_str(&lead.label_list().taxonomy.to_json()).unwrap();
    let ids: Vec<&str> = leads["classes"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    let mut unique = ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), ids.len(), "no two labels share an id");
}
