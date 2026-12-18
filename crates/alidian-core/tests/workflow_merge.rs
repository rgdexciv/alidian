//! Task packages: the Lead sends a task as a file, someone works in it, and
//! the Lead merges what comes back, a task at a time.

mod draw_common;
use alidian_core::keymap::ALT;
use alidian_core::session::Session;
use draw_common::{at, drag_world, key, key_with, objects, open, steps};
use serde_json::{json, Value};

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

/// A different browser for each person: its own random part of every id.
fn seed_for(name: &str) -> u32 {
    name.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
}

/// The Lead's main file: the yard split in two, a polygon of the Lead's in each half.
fn master() -> (Session, Vec<String>) {
    master_in(open())
}

/// The same, in a browser of its own.
fn master_in(mut s: Session) -> (Session, Vec<String>) {
    s.run("who.set", &json!({ "name": "Ana", "role": "lead" })).unwrap();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let tasks = task_ids(&s);
    s.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
    s.run("task.open", &json!({ "id": tasks[1] })).unwrap();
    polygon(&mut s, 14.0, 1.0).unwrap();
    s.run("task.close", &Value::Null).unwrap();
    (s, tasks)
}

/// A package opened by an annotator called `name`.
fn annotator(package: &str, name: &str) -> Session {
    let mut s = open();
    s.seed(seed_for(name), 1);
    s.project_load(package, true).unwrap();
    s.run("who.set", &json!({ "name": name, "role": "annotator" })).unwrap();
    s
}

fn names_in(s: &Session, task: &str) -> Vec<String> {
    let mut out: Vec<String> = objects(s).iter().filter(|o| o["task"] == task).map(|o| o["name"].as_str().unwrap().to_string()).collect();
    out.sort();
    out
}

#[test]
fn a_package_holds_its_task_and_opens_on_it() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    let v: Value = serde_json::from_str(&package).unwrap();
    assert_eq!(v["package"]["task"], tasks[0]);
    let mut ken = annotator(&package, "Ken");
    assert_eq!(work(&ken)["open"], tasks[0], "a package opens on its task");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    assert!(polygon(&mut ken, 14.0, 10.0).is_err(), "the other half is someone else's");
    // Only the Lead sends packages.
    assert!(ken.package_json(&tasks[0]).unwrap_err().contains("Lead"));
    lead.run("who.set", &json!({ "role": "reviewer" })).unwrap();
    assert!(lead.package_json(&tasks[0]).is_err());
}

#[test]
fn merging_replaces_only_that_task() {
    let (mut lead, tasks) = master();
    let mut ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    ken.run("task.act", &json!({ "action": "start" })).unwrap();
    ken.run("task.act", &json!({ "action": "submit" })).unwrap();
    // Meanwhile the Lead changes the other task.
    lead.run("task.open", &json!({ "id": tasks[1] })).unwrap();
    polygon(&mut lead, 14.0, 10.0).unwrap();
    lead.run("task.close", &Value::Null).unwrap();

    let said = lead.merge_packages(&[ken.project_json()]).unwrap();
    assert!(said.contains("Area 1 of 2"), "{said}");
    assert_eq!(names_in(&lead, &tasks[0]), ["Polygon 1", "Polygon 3"]);
    assert_eq!(names_in(&lead, &tasks[1]), ["Polygon 2", "Polygon 3"], "the other task is the Lead's own still");
    assert_eq!(work(&lead)["tasks"][0]["state"], "submitted");
    assert!(work(&lead)["log"].as_array().unwrap().iter().any(|e| e["who"] == "Ken" && e["what"] == "Draw polygon"));
}

#[test]
fn painted_points_of_the_task_come_back() {
    let (mut lead, tasks) = master();
    let mut ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    ken.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut ken, "k", ALT);
    drag_world(&mut ken, at(-0.5, -0.5, 0.0), at(20.5, 20.5, 0.0));
    let (mine, theirs) = (2 * 21 + 2, 2 * 21 + 18);
    assert_eq!(ken.painted_class(0, mine).as_deref(), Some("ground"));
    lead.merge_packages(&[ken.project_json()]).unwrap();
    assert_eq!(lead.painted_class(0, mine).as_deref(), Some("ground"));
    assert_eq!(lead.painted_class(0, theirs), None);
}

#[test]
fn two_copies_of_a_task_are_a_conflict_the_lead_settles() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    let mut ken = annotator(&package, "Ken");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    let mut mia = annotator(&package, "Mia");
    polygon(&mut mia, 4.0, 14.0).unwrap();
    polygon(&mut mia, 1.0, 14.0).unwrap();
    let said = lead.merge_packages(&[ken.project_json(), mia.project_json()]).unwrap();
    assert!(said.contains("two copies") || said.contains("2 copies"), "{said}");
    assert_eq!(names_in(&lead, &tasks[0]), ["Polygon 1"], "nothing merged until the Lead picks");
    let conflicts = work(&lead)["conflicts"].clone();
    assert_eq!(conflicts[0]["task"], tasks[0]);
    assert_eq!(conflicts[0]["copies"].as_array().unwrap().len(), 2);
    lead.run("task.merge_pick", &json!({ "task": tasks[0], "copy": 1 })).unwrap();
    assert_eq!(names_in(&lead, &tasks[0]).len(), 3, "Mia's copy: her two and the Lead's first");
    assert!(work(&lead)["conflicts"].as_array().unwrap().is_empty());
}

#[test]
fn merging_the_same_package_twice_changes_nothing_more() {
    let (mut lead, tasks) = master();
    let mut ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    let back = ken.project_json();
    lead.merge_packages(&[back.clone()]).unwrap();
    let (objects_once, steps_once, log_once) = (objects(&lead), steps(&lead), work(&lead)["log_count"].clone());
    // The send is taken: the same copy again is refused, and nothing changes.
    assert!(lead.merge_packages(&[back.clone(), back]).unwrap_err().contains("already merged"));
    assert_eq!(objects(&lead), objects_once);
    assert_eq!(steps(&lead), steps_once);
    assert_eq!(work(&lead)["log_count"], log_once);
}

#[test]
fn a_package_from_another_master_or_damaged_is_refused() {
    let (mut lead, tasks) = master();
    let before = objects(&lead);
    let mut elsewhere = open();
    elsewhere.seed(seed_for("another lead"), 2);
    let (mut other, other_tasks) = master_in(elsewhere);
    let stranger = annotator(&other.package_json(&other_tasks[0]).unwrap(), "Ken").project_json();
    let said = lead.merge_packages(&[stranger, "not a project".into(), lead.project_json()]).unwrap_err();
    assert!(said.contains("another main file"), "{said}");
    assert!(said.contains("could not be read"), "{said}");
    assert!(said.contains("not a package"), "{said}");
    assert_eq!(objects(&lead), before);
    // A package for a task the main file has since deleted.
    let mut lead2 = open();
    lead2.run("who.set", &json!({ "name": "Ana", "role": "lead" })).unwrap();
    lead2.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let t = task_ids(&lead2);
    let package = lead2.package_json(&t[0]).unwrap();
    lead2.run("task.delete", &json!({ "id": t[0] })).unwrap();
    assert!(lead2.merge_packages(&[package]).unwrap_err().contains("no longer has"));
    // Only the Lead merges.
    lead.run("who.set", &json!({ "role": "annotator" })).unwrap();
    assert!(lead.merge_packages(&[]).unwrap_err().contains("Lead"));
    let _ = tasks;
}

#[test]
fn merge_is_one_undoable_step() {
    let (mut lead, tasks) = master();
    let mut ken = annotator(&lead.package_json(&tasks[0]).unwrap(), "Ken");
    polygon(&mut ken, 4.0, 10.0).unwrap();
    ken.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut ken, "k", ALT);
    drag_world(&mut ken, at(0.5, 0.5, 0.0), at(8.5, 8.5, 0.0));
    let before = objects(&lead);
    lead.merge_packages(&[ken.project_json()]).unwrap();
    assert_eq!(steps(&lead).last().unwrap(), "Merge Area 1 of 2");
    lead.run("edit.undo", &Value::Null).unwrap();
    assert_eq!(objects(&lead), before);
    assert_eq!(lead.painted_class(0, 3 * 21 + 3), None);
    lead.run("edit.redo", &Value::Null).unwrap();
    assert_eq!(lead.painted_class(0, 3 * 21 + 3).as_deref(), Some("ground"));
}

#[test]
fn a_package_cannot_change_other_tasks_or_its_own_bounds() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    // After sending, the Lead paints in the other task.
    lead.run("task.open", &json!({ "id": tasks[1] })).unwrap();
    lead.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut lead, "k", ALT);
    drag_world(&mut lead, at(12.5, 0.5, 0.0), at(19.5, 8.5, 0.0));
    lead.run("task.close", &Value::Null).unwrap();
    let theirs = 2 * 21 + 15;
    assert_eq!(lead.painted_class(0, theirs).as_deref(), Some("ground"));

    // A copy that claims more than its task: points in the other half, the
    // whole yard as its area, and a line in the other task's log.
    let ken = annotator(&package, "Ken");
    let mut v: Value = serde_json::from_str(&ken.project_json()).unwrap();
    let scan = "yard|471";
    let t = v["work"]["tasks"].as_array_mut().unwrap().iter_mut().find(|t| t["id"] == tasks[0]).unwrap();
    // And a run of four billion points, cut to the scan before anything is read.
    t["touched"] = json!({ scan: [[0, 4_000_000_000u64], [theirs, 1]] });
    t["scope"] = json!({ "kind": "area", "ring": [[0.0, 0.0], [1e7, 0.0], [1e7, 1e7], [0.0, 1e7]] });
    t["assignee"] = json!("Ken");
    t["state"] = json!("accepted");
    t["active_ms"] = json!(9_000_000_000_000u64);
    t["reworks"] = json!(40);
    v["work"]["log"].as_array_mut().unwrap().push(json!({ "id": "forged-1", "at": 1, "who": "Ken", "role": "lead", "task": tasks[1], "what": "Forged" }));
    let scope_before = work_scope(&lead, 0);
    lead.merge_packages(&[v.to_string()]).unwrap();
    assert_eq!(lead.painted_class(0, theirs).as_deref(), Some("ground"), "the other task's paint stays");
    assert_eq!(work_scope(&lead, 0), scope_before, "a task's area is the Lead's");
    assert!(!lead_log(&lead).iter().any(|e| e == "Forged"), "lines of other tasks are not taken");
    let record = serde_json::from_str::<Value>(&lead.snapshot("work")).unwrap()["tasks"][0].clone();
    assert_eq!(record["state"], "to_do", "a package does not accept its own task");
    assert_eq!(record["reworks"], 0);
    assert!(record["active_ms"].as_u64().unwrap() < 3_600_000, "time is at most the time since sending");
    // A task under review here takes no package.
    lead.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    for action in ["start", "submit", "review"] {
        lead.run("task.act", &json!({ "action": action })).unwrap();
    }
    assert!(lead.merge_packages(&[annotator(&package, "Ken").project_json()]).unwrap_err().contains("In review"));
}

fn work_scope(s: &Session, task: usize) -> Value {
    serde_json::from_str::<Value>(&s.snapshot("work")).unwrap()["tasks"][task]["scope"].clone()
}

fn lead_log(s: &Session) -> Vec<String> {
    serde_json::from_str::<Value>(&s.snapshot("work")).unwrap()["log"].as_array().unwrap().iter().map(|e| e["what"].as_str().unwrap_or("").to_string()).collect()
}

#[test]
fn time_and_area_are_judged_by_the_main_file() {
    let (mut lead, tasks) = master();
    let package = lead.package_json(&tasks[0]).unwrap();
    let ken = annotator(&package, "Ken");
    let mut v: Value = serde_json::from_str(&ken.project_json()).unwrap();
    // A copy claiming another send is refused outright.
    let mut forged = v.clone();
    forged["package"]["sent"] = json!(1);
    assert!(lead.merge_packages(&[forged.to_string()]).unwrap_err().contains("already merged"));
    // The real send, said to have taken a year of work.
    let t = v["work"]["tasks"].as_array_mut().unwrap().iter_mut().find(|t| t["id"] == tasks[0]).unwrap();
    t["active_ms"] = json!(31_536_000_000u64);
    // And it paints a free point in the other half, whose place the main file has loaded.
    let elsewhere = 2 * 21 + 18;
    t["touched"] = json!({ "yard|471": [[elsewhere, 1]] });
    let mut runs: Vec<Value> = Vec::new();
    if elsewhere > 0 {
        runs.push(json!([elsewhere, 0]));
    }
    runs.push(json!([1, 1]));
    runs.push(json!([471 - elsewhere - 1, 0]));
    v["painted"] = json!({ "codes": ["ground"], "scans": { "yard|471": { "total": 471, "runs": runs } } });
    lead.merge_packages(&[v.to_string()]).unwrap();
    let record = serde_json::from_str::<Value>(&lead.snapshot("work")).unwrap()["tasks"][0].clone();
    assert!(record["active_ms"].as_u64().unwrap() < 3_600_000, "{record}");
    assert_eq!(lead.painted_class(0, elsewhere), None, "outside the task's area");
}
