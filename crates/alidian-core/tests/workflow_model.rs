//! The workflow model: hats, task states and who may change them, scopes,
//! runs of painted points, comments, the log and metrics.

use alidian_core::workflow::{runs_add, runs_contains, task_metrics, transition, Action, Comment, IssueKind, LogEntry, Person, Role, Scope, TaskId, TaskState, WorkTask};
use TaskState::*;

#[test]
fn every_state_change_follows_the_rules_for_each_role() {
    // The spec's table: who may take each step, and from where.
    let allowed = |from: TaskState, action: Action, role: Role| -> Option<TaskState> {
        let or_lead = |who: Role| role == who || role == Role::Lead;
        match (from, action) {
            (ToDo | Rework, Action::Start) if or_lead(Role::Annotator) => Some(InProgress),
            (InProgress, Action::Submit) if or_lead(Role::Annotator) => Some(Submitted),
            (Submitted, Action::Review) if or_lead(Role::Reviewer) => Some(InReview),
            (InReview, Action::Accept) if or_lead(Role::Reviewer) => Some(Accepted),
            (InReview, Action::Reject) if or_lead(Role::Reviewer) => Some(Rework),
            (Accepted, Action::Reopen) if role == Role::Lead => Some(InReview),
            _ => None,
        }
    };
    let mut checked = 0;
    for from in TaskState::ALL {
        for action in Action::ALL {
            for role in Role::ALL {
                assert_eq!(transition(from, action, role).ok(), allowed(from, action, role), "{from:?} {action:?} as {role:?}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 6 * 6 * 3);
}

#[test]
fn a_refusal_names_who_may_do_it() {
    let no = transition(InReview, Action::Accept, Role::Annotator).unwrap_err();
    assert!(no.contains("Reviewer or Lead"), "{no}");
    let no = transition(ToDo, Action::Submit, Role::Annotator).unwrap_err();
    assert!(no.contains("In progress") && no.contains("To do"), "{no}");
}

#[test]
fn names_are_cleaned_and_an_empty_one_refused() {
    assert_eq!(Person::clean_name("  Ken   Watanabe ").unwrap(), "Ken Watanabe");
    assert!(Person::clean_name("   ").is_err());
    assert_eq!(Person::clean_name(&"x".repeat(80)).unwrap().chars().count(), 40);
    assert_eq!(Person { name: "Ken".into(), role: Role::Reviewer }.title(), "Reviewer: Ken");
    assert_eq!(Person::default().title(), "Annotator");
}

#[test]
fn scopes_hold_frames_and_areas() {
    let frames = Scope::Frames { from: 10, to: 19 };
    assert!(frames.contains_frame(10) && frames.contains_frame(19));
    assert!(!frames.contains_frame(9) && !frames.contains_frame(20));
    assert!(frames.contains_xy([1e6, -1e6]), "frames hold every place");
    assert_eq!(frames.title(), "Frames 11–20");
    assert_eq!(Scope::Frames { from: 4, to: 4 }.title(), "Frame 5");
    let area = Scope::area(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]).unwrap();
    assert!(area.contains_xy([5.0, 5.0]) && !area.contains_xy([15.0, 5.0]));
    assert!(area.contains_frame(1234), "an area holds every frame");
    assert_eq!(area.title(), "An area of 100 m²");
    assert!(Scope::area(vec![[0.0, 0.0], [1.0, 1.0]]).is_err());
    assert!(Scope::area(vec![[0.0, 0.0], [1.0, f64::NAN], [2.0, 0.0]]).is_err());
    assert_eq!(Scope::Whole.title(), "The whole scene");
}

#[test]
fn index_runs_merge_and_answer() {
    let mut runs = Vec::new();
    runs_add(&mut runs, &[5, 3, 4, 10]);
    assert_eq!(runs, vec![[3, 3], [10, 1]]);
    runs_add(&mut runs, &[6, 9, 4]);
    assert_eq!(runs, vec![[3, 4], [9, 2]]);
    assert!(runs_contains(&runs, 3) && runs_contains(&runs, 6) && runs_contains(&runs, 10));
    assert!(!runs_contains(&runs, 2) && !runs_contains(&runs, 7) && !runs_contains(&runs, 11));
    runs_add(&mut runs, &[u32::MAX, 7, 8]);
    assert_eq!(runs, vec![[3, 8], [u32::MAX, 1]]);
    assert!(runs_contains(&runs, u32::MAX));
    runs_add(&mut runs, &[]);
    assert_eq!(runs.len(), 2);
}

#[test]
fn metrics_count_objects_edits_and_time() {
    let mut task = WorkTask::new(TaskId("t1".into()), "Task 1".into(), Scope::Whole);
    task.active_ms = 30 * 60_000;
    task.rejects = 1;
    task.reworks = 1;
    let m = task_metrics(&task, 12, 40, 3);
    assert_eq!((m.objects, m.edits, m.findings, m.rejects, m.reworks), (12, 40, 3, 1, 1));
    assert!((m.per_hour - 24.0).abs() < 1e-9);
    task.active_ms = 30_000;
    assert_eq!(task_metrics(&task, 12, 40, 3).per_hour, 0.0, "under a minute says nothing per hour");
}

#[test]
fn the_model_round_trips_through_json() {
    let mut task = WorkTask::new(TaskId("t1".into()), "Area 1 of 4".into(), Scope::area(vec![[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]]).unwrap());
    task.state = Rework;
    task.assignee = Some("Ken".into());
    runs_add(task.touched.entry("hills.las|400000".into()).or_default(), &[1, 2, 3]);
    let back: WorkTask = serde_json::from_str(&serde_json::to_string(&task).unwrap()).unwrap();
    assert_eq!(back, task);
    // Fields added later take their defaults when a file lacks them.
    let old: WorkTask = serde_json::from_str(r#"{"id":"t2","name":"Task 2","scope":{"kind":"frames","from":0,"to":9}}"#).unwrap();
    assert_eq!((old.state, old.rejects, old.touched.len()), (ToDo, 0, 0));
    let c = Comment { id: "c1".into(), task: TaskId("t1".into()), author: "Mia".into(), role: Role::Reviewer, at: 5, kind: IssueKind::WrongLabel, text: "This is a van".into(), object: None, place: Some([1.0, 2.0, 3.0]), resolved: None };
    assert_eq!(serde_json::from_str::<Comment>(&serde_json::to_string(&c).unwrap()).unwrap(), c);
    let e = LogEntry { id: "e1".into(), at: 9, who: "Ken".into(), role: Role::Annotator, task: Some(TaskId("t1".into())), what: "Draw box".into(), objects: Vec::new() };
    assert_eq!(serde_json::from_str::<LogEntry>(&serde_json::to_string(&e).unwrap()).unwrap(), e);
    assert_eq!(IssueKind::ALL.len(), 6);
}
