//! Hats, tasks and ownership: objects belong to the task they were made in,
//! other tasks' objects are read-only to every tool, and a task keeps to its
//! frames or its area.

mod draw_common;
use alidian_core::session::Session;
use draw_common::{at, ctrl, drag_world, key, message, objects, open, steps};
use serde_json::{json, Value};

fn work(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("work")).unwrap()
}

fn task_ids(s: &Session) -> Vec<Value> {
    work(s)["tasks"].as_array().unwrap().iter().map(|t| t["id"].clone()).collect()
}

fn task_names(s: &Session) -> Vec<String> {
    work(s)["tasks"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

/// The yard (20 by 20 m), with the hat of a Lead called Ana.
fn lead_yard() -> Session {
    let mut s = open();
    s.run("who.set", &json!({ "name": "Ana", "role": "lead" })).unwrap();
    s
}

/// A 3 by 3 m square drawn with the polygon tool from (x, y) in the yard.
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

/// A recording of 25 frames without positions, beside the yard.
fn with_frames(s: &mut Session) {
    s.recording_open("drive", "KITTI drive", (0..25).map(|i| f64::from(i) * 0.1).collect(), Vec::new(), false);
}

#[test]
fn the_hat_is_kept_and_shown() {
    let mut s = open();
    assert!(s.run("who.set", &json!({ "name": "   ", "role": "annotator" })).unwrap_err().contains("Type your name"));
    s.run("who.set", &json!({ "name": "  Ken  ", "role": "annotator" })).unwrap();
    let settings: Value = serde_json::from_str(&s.snapshot("settings")).unwrap();
    assert_eq!(settings["person"], json!({ "name": "Ken", "role": "annotator" }));
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert_eq!(status["work"], "Annotator: Ken");
    assert!(s.run("who.set", &json!({ "name": "Ken", "role": "boss" })).is_err());
}

#[test]
fn splitting_by_frames_and_area_makes_tasks() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 2 })).unwrap();
    assert_eq!(task_names(&s), ["Area 1 of 4", "Area 2 of 4", "Area 3 of 4", "Area 4 of 4"]);
    // The tiles cover the yard: its far corners fall in the first and the last.
    let w = work(&s);
    let ring = |t: usize| w["tasks"][t]["scope"]["ring"].as_array().unwrap().iter().map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()]).collect::<Vec<_>>();
    let holds = |r: &[[f64; 2]], p: [f64; 3]| {
        let (lo, hi) = r.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
        (lo[0]..=hi[0]).contains(&p[0]) && (lo[1]..=hi[1]).contains(&p[1])
    };
    assert!(holds(&ring(0), at(0.0, 0.0, 0.0)) && holds(&ring(3), at(20.0, 20.0, 0.0)));
    // Splitting again replaces tasks nobody has worked in.
    with_frames(&mut s);
    s.run("task.split_frames", &json!({ "per": 10 })).unwrap();
    assert_eq!(task_names(&s), ["Frames 1–10", "Frames 11–20", "Frames 21–25"]);
    // Only the Lead splits.
    s.run("who.set", &json!({ "name": "Ken", "role": "annotator" })).unwrap();
    assert!(s.run("task.split_frames", &json!({ "per": 5 })).unwrap_err().contains("Lead"));
}

#[test]
fn a_split_with_work_in_it_is_kept() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    s.run("task.open", &json!({ "id": task_ids(&s)[0] })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
    let no = s.run("task.split_area", &json!({ "columns": 3, "rows": 3 })).unwrap_err();
    assert!(no.contains("Area 1 of 2"), "{no}");
    assert_eq!(task_names(&s).len(), 2);
}

#[test]
fn new_objects_belong_to_the_open_task() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let tasks = task_ids(&s);
    s.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
    assert_eq!(objects(&s)[0]["task"], tasks[0]);
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert_eq!(status["work"], "Area 1 of 2 · To do · Lead: Ana");
    // With no task open, what is drawn is the master's own.
    s.run("task.close", &Value::Null).unwrap();
    polygon(&mut s, 14.0, 1.0).unwrap();
    assert!(objects(&s)[1]["task"].is_null());
}

#[test]
fn other_tasks_objects_are_read_only_to_every_tool() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let tasks = task_ids(&s);
    s.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    s.run("label.pick", &json!({ "id": "lane" })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
    polygon(&mut s, 6.0, 1.0).unwrap();
    let (a, b) = (objects(&s)[0]["id"].clone(), objects(&s)[1]["id"].clone());

    s.run("task.open", &json!({ "id": tasks[1] })).unwrap();
    let before = objects(&s);
    let tries: Vec<(&str, Value)> = vec![
        ("draw.rename", json!({ "id": a, "name": "Mine now" })),
        ("draw.select", json!({ "id": a })),
        ("draw.update", json!({ "id": a, "cx": 1.0 })),
        ("draw.z_set", json!({ "z": 105.0 })),
        ("draw.z_ground", Value::Null),
        ("draw.flatten", json!({ "z": 101.0 })),
        ("draw.offset", Value::Null),
        ("draw.clone", Value::Null),
        ("label.assign", json!({ "id": "crosswalk" })),
        ("attr.set", json!({ "key": "direction", "value": "Oncoming" })),
        ("link.add", json!({ "kind": "boundary", "to": b })),
        ("draw.select", json!({ "id": b, "add": true })),
        ("draw.merge", Value::Null),
        ("draw.delete", Value::Null),
        ("edit.undo", Value::Null),
        ("edit.undo_to", json!({ "step": 0 })),
    ];
    let mut refusals = Vec::new();
    for (id, args) in tries {
        if let Err(why) = s.run(id, &args) {
            refusals.push(why);
        }
        assert_eq!(objects(&s), before, "{id} changed another task's object");
    }
    assert!(refusals.first().is_some_and(|r| r.contains("Area 1 of 2")), "{refusals:?}");
    // Keys and the corner tool do no better.
    key(&mut s, "Delete");
    ctrl(&mut s, "z");
    s.run("draw.select", &json!({ "id": a })).unwrap();
    s.run("draw.edit", &Value::Null).unwrap();
    drag_world(&mut s, at(1.0, 1.0, 0.0), at(2.0, 2.5, 0.0));
    assert_eq!(objects(&s), before);
    assert!(message(&s).contains("Area 1 of 2"), "{}", message(&s));
    assert_eq!(steps(&s).len(), 2, "nothing new in the history");
}

#[test]
fn undo_waits_for_its_own_task() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let tasks = task_ids(&s);
    s.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
    s.run("task.open", &json!({ "id": tasks[1] })).unwrap();
    assert!(s.run("edit.undo", &Value::Null).unwrap_err().contains("Area 1 of 2"));
    s.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    s.run("edit.undo", &Value::Null).unwrap();
    assert!(objects(&s).is_empty());
}

#[test]
fn drawing_outside_the_scope_is_refused() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    s.run("task.open", &json!({ "id": task_ids(&s)[0] })).unwrap();
    let no = polygon(&mut s, 14.0, 1.0).unwrap_err();
    assert!(no.contains("outside"), "{no}");
    assert!(objects(&s).is_empty());
    polygon(&mut s, 1.0, 1.0).unwrap();
    assert_eq!(objects(&s).len(), 1);

    let mut s = lead_yard();
    with_frames(&mut s);
    s.run("task.split_frames", &json!({ "per": 10 })).unwrap();
    s.run("task.open", &json!({ "id": task_ids(&s)[0] })).unwrap();
    s.run("frame.goto", &json!({ "frame": 15 })).unwrap();
    let no = polygon(&mut s, 1.0, 1.0).unwrap_err();
    assert!(no.contains("Frame 15") && no.contains("Frames 1–10"), "{no}");
    s.run("frame.goto", &json!({ "frame": 3 })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
}

#[test]
fn painting_in_an_area_task_keeps_to_the_area_and_records_its_points() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    s.run("task.open", &json!({ "id": task_ids(&s)[0] })).unwrap();
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    s.run("seg.box", &Value::Null).unwrap();
    drag_world(&mut s, at(-1.0, -1.0, 0.0), at(21.0, 21.0, 0.0));
    // The yard's points go row by row, 21 to a row.
    let index = |x: u32, y: u32| y * 21 + x;
    assert_eq!(s.painted_class(0, index(2, 2)).as_deref(), Some("ground"));
    assert_eq!(s.painted_class(0, index(18, 2)), None, "the other half is another task's");
    // The runs are kept in the project file (the topic leaves them out).
    let project: Value = serde_json::from_str(&s.project_json()).unwrap();
    let touched = project["work"]["tasks"][0]["touched"].as_object().unwrap().values().next().unwrap().clone();
    let has = |i: u32| touched.as_array().unwrap().iter().any(|r| (r[0].as_u64().unwrap()..r[0].as_u64().unwrap() + r[1].as_u64().unwrap()).contains(&u64::from(i)));
    assert!(has(index(2, 2)) && !has(index(18, 2)));
}

#[test]
fn state_changes_follow_the_hat() {
    let mut s = lead_yard();
    s.run("task.split_area", &json!({ "columns": 1, "rows": 1 })).unwrap();
    s.run("task.open", &json!({ "id": task_ids(&s)[0] })).unwrap();
    s.run("who.set", &json!({ "name": "Ken", "role": "annotator" })).unwrap();
    let act = |s: &mut Session, a: &str| s.run("task.act", &json!({ "action": a }));
    act(&mut s, "start").unwrap();
    act(&mut s, "submit").unwrap();
    assert!(act(&mut s, "review").unwrap_err().contains("Reviewer or Lead"));
    s.run("who.set", &json!({ "name": "Mia", "role": "reviewer" })).unwrap();
    act(&mut s, "review").unwrap();
    act(&mut s, "accept").unwrap();
    assert_eq!(work(&s)["tasks"][0]["state"], "accepted");
    assert!(act(&mut s, "fly").is_err());
}

#[test]
fn without_tasks_nothing_is_read_only() {
    let mut s = open();
    polygon(&mut s, 1.0, 1.0).unwrap();
    s.run("who.set", &json!({ "name": "Mia", "role": "reviewer" })).unwrap();
    let id = objects(&s)[0]["id"].clone();
    s.run("draw.rename", &json!({ "id": id, "name": "Kerb" })).unwrap();
    assert_eq!(objects(&s)[0]["name"], "Kerb");
    assert!(objects(&s)[0]["task"].is_null());
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert_eq!(status["work"], "Reviewer: Mia");
}

#[test]
fn older_projects_open_and_tasks_round_trip() {
    let mut s = lead_yard();
    let older = s.project_json();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let tasks = task_ids(&s);
    s.run("task.open", &json!({ "id": tasks[0] })).unwrap();
    polygon(&mut s, 1.0, 1.0).unwrap();
    let text = s.project_json();

    let mut t = open();
    t.project_load(&text, false).unwrap();
    assert_eq!(work(&t)["tasks"], work(&s)["tasks"]);
    assert_eq!(objects(&t)[0]["task"], tasks[0]);
    assert!(work(&t)["log"].as_array().unwrap().iter().any(|e| e["what"] == "Draw polygon" && e["who"] == "Ana"));

    let mut u = open();
    u.project_load(&older, false).unwrap();
    assert!(work(&u)["tasks"].as_array().unwrap().is_empty());
}
