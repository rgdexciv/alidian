//! The permanent log and metrics: who changed what and when, how long a task
//! was worked on, and what each task holds, as a panel and as CSV.

mod draw_common;
use alidian_core::session::Session;
use draw_common::{at, click, ctrl, open, panel, widget};
use serde_json::{json, Value};

fn work(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("work")).unwrap()
}

fn task_ids(s: &Session) -> Vec<Value> {
    work(s)["tasks"].as_array().unwrap().iter().map(|t| t["id"].clone()).collect()
}

fn polygon(s: &mut Session, x: f64, y: f64) {
    s.run("draw.polygon", &Value::Null).unwrap();
    for [dx, dy] in [[0.0, 0.0], [3.0, 0.0], [3.0, 3.0], [0.0, 3.0]] {
        click(s, at(x + dx, y + dy, 0.0));
    }
    s.run("draw.finish", &Value::Null).unwrap();
}

/// The yard split in two by Ana, the first half opened by Ken.
fn ken_in_the_first() -> Session {
    let mut s = open();
    s.set_epoch(1_765_000_000_000.0);
    s.run("who.set", &json!({ "name": "Ana", "role": "lead" })).unwrap();
    s.run("task.split_area", &json!({ "columns": 2, "rows": 1 })).unwrap();
    let t = task_ids(&s)[0].clone();
    s.run("task.open", &json!({ "id": t })).unwrap();
    s.run("who.set", &json!({ "name": "Ken", "role": "annotator" })).unwrap();
    s
}

fn active(s: &Session) -> u64 {
    work(s)["tasks"][0]["active_ms"].as_u64().unwrap()
}

#[test]
fn active_time_counts_only_while_someone_works() {
    let mut s = ken_in_the_first();
    s.run("task.act", &json!({ "action": "start" })).unwrap();
    let start = active(&s);
    for _ in 0..60 {
        s.advance(1000.0);
    }
    assert!((active(&s) - start).abs_diff(60_000) <= 1000, "a minute after doing something: {}", active(&s) - start);
    for _ in 0..240 {
        s.advance(1000.0);
    }
    assert!((active(&s) - start).abs_diff(120_000) <= 1000, "idle after two minutes: {}", active(&s) - start);
    // Without a task open, no task gains time.
    s.run("task.close", &Value::Null).unwrap();
    let held = active(&s);
    for _ in 0..10 {
        s.advance(1000.0);
    }
    assert_eq!(active(&s), held);
}

#[test]
fn every_step_and_state_change_is_logged_with_its_hat() {
    let mut s = ken_in_the_first();
    s.run("task.act", &json!({ "action": "start" })).unwrap();
    polygon(&mut s, 1.0, 1.0);
    let log = work(&s)["log"].as_array().unwrap().clone();
    let t = task_ids(&s)[0].clone();
    let drawn = log.iter().find(|e| e["what"] == "Draw polygon").expect("the step is in the log");
    assert_eq!((drawn["who"].clone(), drawn["role"].clone(), drawn["task"].clone()), (json!("Ken"), json!("annotator"), t));
    assert!(drawn["at"].as_u64().unwrap() >= 1_765_000_000_000, "wall-clock time");
    assert!(log.iter().any(|e| e["what"] == "Start Area 1 of 2" && e["who"] == "Ken"));
    assert!(log.iter().any(|e| e["what"] == "Split into 2 tasks" && e["who"] == "Ana"));
}

#[test]
fn undo_is_logged_too() {
    let mut s = ken_in_the_first();
    polygon(&mut s, 1.0, 1.0);
    ctrl(&mut s, "z");
    ctrl(&mut s, "y");
    let whats: Vec<String> = work(&s)["log"].as_array().unwrap().iter().map(|e| e["what"].as_str().unwrap().to_string()).collect();
    assert!(whats.ends_with(&["Draw polygon".to_string(), "Undo Draw polygon".to_string(), "Redo Draw polygon".to_string()]), "{whats:?}");
}

#[test]
fn metrics_csv_has_a_row_per_task() {
    let mut s = ken_in_the_first();
    s.run("task.act", &json!({ "action": "start" })).unwrap();
    polygon(&mut s, 1.0, 1.0);
    polygon(&mut s, 5.0, 5.0);
    let csv = s.metrics_csv();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "task,state,assignee,active minutes,objects,objects per hour,edits,findings,rejects,reworks");
    assert_eq!(lines.len(), 4, "a row per task and the total: {csv}");
    assert!(lines[1].starts_with("Area 1 of 2,In progress,,"), "{}", lines[1]);
    let cells: Vec<&str> = lines[1].split(',').collect();
    assert_eq!((cells[4], cells[6]), ("2", "3"), "two objects; the start and two steps");
    assert!(lines[3].starts_with("Total,"));
    // The panel shows the same.
    let p = panel(&s, "metrics");
    assert!(widget(&p, "Area 1 of 2").is_some(), "{p}");
}

#[test]
fn a_long_log_stays_small_in_the_panel() {
    let mut s = ken_in_the_first();
    polygon(&mut s, 1.0, 1.0);
    for _ in 0..1500 {
        ctrl(&mut s, "z");
        ctrl(&mut s, "y");
    }
    let w = work(&s);
    assert!(w["log_count"].as_u64().unwrap() > 3000);
    assert!(w["log"].as_array().unwrap().len() <= 200, "the topic carries the newest lines only");
    let history = panel(&s, "history").to_string();
    assert!(history.contains("Redo Draw polygon"), "the newest lines show");
    let rows = history.matches("Redo Draw polygon").count() + history.matches("Undo Draw polygon").count();
    assert!(rows <= 50, "{rows} log rows in the panel");
}
