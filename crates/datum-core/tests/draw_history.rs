use datum_core::draw::{History, Ids, Object, ObjectId, Objects, Shape};

fn line(id: &ObjectId, x: f64) -> Object {
    Object { id: id.clone(), name: format!("Line at {x}"), shape: Shape::Polyline { points: vec![[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0]] }, frame: None }
}

fn names(objects: &Objects) -> Vec<String> {
    objects.iter().map(|o| o.name.clone()).collect()
}

#[test]
fn undo_restores_every_object_a_step_touched() {
    let mut ids = Ids::new(7);
    let (a, b) = (ids.next(), ids.next());
    let (mut objects, mut history) = (Objects::default(), History::default());
    assert!(history.apply(&mut objects, "Draw polyline", 10, vec![(a.clone(), Some(line(&a, 0.0)))]));
    assert!(history.apply(&mut objects, "Draw polyline", 20, vec![(b.clone(), Some(line(&b, 5.0)))]));
    // One step that moves one line and deletes the other.
    assert!(history.apply(&mut objects, "Move and delete", 30, vec![(a.clone(), Some(line(&a, 2.0))), (b.clone(), None)]));
    assert_eq!(names(&objects), ["Line at 2"]);

    assert_eq!(history.undo(&mut objects).as_deref(), Some("Move and delete"));
    assert_eq!(names(&objects), ["Line at 0", "Line at 5"]);
    assert_eq!(history.undo(&mut objects).as_deref(), Some("Draw polyline"));
    assert_eq!(history.undo(&mut objects).as_deref(), Some("Draw polyline"));
    assert!(objects.is_empty());
    assert_eq!(history.undo(&mut objects), None, "nothing more to undo");
}

#[test]
fn redo_replays_and_a_new_step_drops_the_redo_tail() {
    let mut ids = Ids::new(1);
    let (a, b, c) = (ids.next(), ids.next(), ids.next());
    let (mut objects, mut history) = (Objects::default(), History::default());
    history.apply(&mut objects, "First", 1, vec![(a.clone(), Some(line(&a, 0.0)))]);
    history.apply(&mut objects, "Second", 2, vec![(b.clone(), Some(line(&b, 1.0)))]);
    history.undo(&mut objects);
    assert_eq!(history.redo(&mut objects).as_deref(), Some("Second"));
    assert_eq!(objects.len(), 2);
    assert_eq!(history.redo(&mut objects), None);

    history.undo(&mut objects);
    history.apply(&mut objects, "Third", 3, vec![(c.clone(), Some(line(&c, 9.0)))]);
    assert_eq!(history.redo(&mut objects), None, "a new step after an undo drops what could have been redone");
    let steps: Vec<(String, bool)> = history.steps().into_iter().map(|s| (s.name, s.undone)).collect();
    assert_eq!(steps, [("First".to_string(), false), ("Third".to_string(), false)]);
}

#[test]
fn undo_to_goes_back_several_steps_at_once() {
    let mut ids = Ids::new(2);
    let (mut objects, mut history) = (Objects::default(), History::default());
    for k in 0..5 {
        let id = ids.next();
        history.apply(&mut objects, &format!("Step {k}"), k, vec![(id.clone(), Some(line(&id, k as f64)))]);
    }
    assert_eq!(history.undo_to(&mut objects, 2), 3, "steps 2, 3 and 4 undone");
    assert_eq!(objects.len(), 2);
    let undone: Vec<bool> = history.steps().iter().map(|s| s.undone).collect();
    assert_eq!(undone, [false, false, true, true, true]);
    assert_eq!(history.undo_to(&mut objects, 4), 0, "a step already undone stays so");
}

#[test]
fn steps_are_named_and_unlimited() {
    let mut ids = Ids::new(3);
    let id = ids.next();
    let (mut objects, mut history) = (Objects::default(), History::default());
    for k in 0..10_000u64 {
        history.apply(&mut objects, "Move", k, vec![(id.clone(), Some(line(&id, k as f64)))]);
    }
    assert_eq!(history.steps().len(), 10_000);
    for _ in 0..10_000 {
        assert!(history.undo(&mut objects).is_some());
    }
    assert!(objects.is_empty(), "back to before the first step");
    assert_eq!(history.steps()[9_999].at, 9_999);
}

#[test]
fn ids_are_unique_across_sessions_with_different_seeds() {
    let (mut one, mut two) = (Ids::new(0x3f9a_0c21_d4e8_b710), Ids::new(0x0000_0000_0000_0001));
    let mut seen = std::collections::HashSet::new();
    for _ in 0..1_000 {
        assert!(seen.insert(one.next()));
        assert!(seen.insert(two.next()));
    }
    assert_eq!(Ids::new(0x3f9a_0c21_d4e8_b710).next().0, "3f9a0c21d4e8b710-1");
}

#[test]
fn a_step_that_changes_nothing_is_not_recorded() {
    let mut ids = Ids::new(4);
    let a = ids.next();
    let (mut objects, mut history) = (Objects::default(), History::default());
    history.apply(&mut objects, "Draw", 1, vec![(a.clone(), Some(line(&a, 0.0)))]);
    assert!(!history.apply(&mut objects, "Move by nothing", 2, vec![(a.clone(), Some(line(&a, 0.0)))]));
    assert!(!history.apply(&mut objects, "Delete nothing", 3, vec![(ObjectId("nobody".into()), None)]));
    assert_eq!(history.steps().len(), 1);
}
