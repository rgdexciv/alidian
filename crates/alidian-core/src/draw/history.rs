//! Every change to the drawing as a named step that can be undone and done
//! again, without limit. A step remembers each object it touched as it was
//! before and after, so undoing never needs to know what the step did.

use super::{Object, ObjectId, Objects};
use std::collections::BTreeSet;

/// A step as the History panel shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct StepInfo {
    pub name: String,
    /// When it was made, in milliseconds from the start of the session.
    pub at: u64,
    pub undone: bool,
}

#[derive(Clone, Debug)]
enum Change {
    Object { id: ObjectId, before: Option<Object>, after: Option<Object> },
    /// Points of a scan given a code: each point with the code it had.
    Points { scan: String, before: Vec<(u32, u8)>, code: u8 },
    /// Points of a scan each given its own code (a merged task).
    Codes { scan: String, before: Vec<(u32, u8)>, after: Vec<(u32, u8)> },
}

#[derive(Clone, Debug)]
struct Step {
    name: String,
    at: u64,
    changes: Vec<Change>,
    /// The task the step was made in, when there are tasks.
    tag: Option<String>,
}

/// What a change touched, as the show reads it: an object before and after
/// (`None` where it did not exist), or the points of a scan whose code changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Touched {
    Object { before: Option<Object>, after: Option<Object> },
    /// The points changed, at most `JOURNAL_POINTS` of them; `count` is how many did.
    Points { scan: String, indices: Vec<u32>, count: usize },
}

/// Entries the journal keeps between two readings, and points one entry lists.
pub const JOURNAL_MOST: usize = 50_000;
pub const JOURNAL_POINTS: usize = 4_000_000;

#[derive(Clone, Debug, Default)]
pub struct History {
    steps: Vec<Step>,
    /// Steps before this one are done; the rest were undone.
    done: usize,
    /// What changes touched since the session last read it (the show reads it).
    journal: Vec<Touched>,
}

fn points_touched(scan: &str, before: &[(u32, u8)]) -> Touched {
    Touched::Points { scan: scan.to_string(), indices: before.iter().take(JOURNAL_POINTS).map(|(i, _)| *i).collect(), count: before.len() }
}

/// What a change touches done (`forward`) or undone.
fn touched_by(change: &Change, forward: bool) -> Touched {
    match change {
        Change::Object { before, after, .. } if forward => Touched::Object { before: before.clone(), after: after.clone() },
        Change::Object { before, after, .. } => Touched::Object { before: after.clone(), after: before.clone() },
        Change::Points { scan, before, .. } | Change::Codes { scan, before, .. } => points_touched(scan, before),
    }
}

impl History {
    /// Everything changes touched since the last call, oldest first.
    pub fn take_journal(&mut self) -> Vec<Touched> {
        std::mem::take(&mut self.journal)
    }

    fn note(&mut self, touched: Touched) {
        if self.journal.len() >= JOURNAL_MOST {
            // Nobody has read it for a long time: the oldest half goes.
            self.journal.drain(..JOURNAL_MOST / 2);
        }
        self.journal.push(touched);
    }

    fn note_change(&mut self, change: &Change, forward: bool) {
        self.note(touched_by(change, forward));
    }

    /// Change the objects as one named step: each id is set to the object
    /// given, or taken out. A step that changes nothing is not recorded, and
    /// `false` says so. Steps that were undone can no longer be done again.
    pub fn apply(&mut self, objects: &mut Objects, name: &str, at: u64, changes: Vec<(ObjectId, Option<Object>)>) -> bool {
        self.apply_tagged(objects, name, at, None, changes)
    }

    /// As `apply`, the step marked with the task it was made in.
    pub fn apply_tagged(&mut self, objects: &mut Objects, name: &str, at: u64, tag: Option<String>, changes: Vec<(ObjectId, Option<Object>)>) -> bool {
        let mut recorded = Vec::new();
        for (id, after) in changes {
            let before = objects.get(&id).cloned();
            if before == after {
                continue;
            }
            objects.set(&id, after.clone());
            recorded.push(Change::Object { id, before, after });
        }
        if recorded.is_empty() {
            return false;
        }
        for change in &recorded {
            self.note_change(change, true);
        }
        self.steps.truncate(self.done);
        self.steps.push(Step { name: name.to_string(), at, changes: recorded, tag });
        self.done = self.steps.len();
        true
    }

    /// Give points of scans one code as one named step: `parts` holds each
    /// scan's key, its point count and the points. A step that changes no
    /// point is not recorded. Returns how many points changed.
    pub fn apply_points(&mut self, objects: &mut Objects, name: &str, at: u64, code: u8, parts: Vec<(String, usize, Vec<u32>)>) -> usize {
        self.apply_points_tagged(objects, name, at, code, None, parts)
    }

    /// As `apply_points`, the step marked with the task it was made in.
    pub fn apply_points_tagged(&mut self, objects: &mut Objects, name: &str, at: u64, code: u8, tag: Option<String>, parts: Vec<(String, usize, Vec<u32>)>) -> usize {
        let mut recorded = Vec::new();
        let mut changed = 0;
        for (scan, total, indices) in parts {
            let before = objects.painted.set(&scan, total, &indices, code);
            if !before.is_empty() {
                changed += before.len();
                recorded.push(Change::Points { scan, before, code });
            }
        }
        if recorded.is_empty() {
            return 0;
        }
        for change in &recorded {
            self.note_change(change, true);
        }
        self.steps.truncate(self.done);
        self.steps.push(Step { name: name.to_string(), at, changes: recorded, tag });
        self.done = self.steps.len();
        changed
    }

    /// Objects and painted points changed together as one named step (a
    /// merged task): `points` holds each scan's key, its point count and
    /// each point's new code. A step that changes nothing is not recorded.
    pub fn apply_mixed(&mut self, objects: &mut Objects, name: &str, at: u64, tag: Option<String>, changes: Vec<(ObjectId, Option<Object>)>, points: Vec<(String, usize, Vec<(u32, u8)>)>) -> bool {
        let mut recorded = Vec::new();
        for (id, after) in changes {
            let before = objects.get(&id).cloned();
            if before == after {
                continue;
            }
            objects.set(&id, after.clone());
            recorded.push(Change::Object { id, before, after });
        }
        for (scan, total, codes) in points {
            let before = objects.painted.set_each(&scan, total, &codes);
            if !before.is_empty() {
                let changed: BTreeSet<u32> = before.iter().map(|(i, _)| *i).collect();
                let after = codes.into_iter().filter(|(i, _)| changed.contains(i)).collect();
                recorded.push(Change::Codes { scan, before, after });
            }
        }
        if recorded.is_empty() {
            return false;
        }
        for change in &recorded {
            self.note_change(change, true);
        }
        self.steps.truncate(self.done);
        self.steps.push(Step { name: name.to_string(), at, changes: recorded, tag });
        self.done = self.steps.len();
        true
    }

    /// A step that only names something the session undoes itself (opening
    /// a project): it changes no object here.
    pub fn mark(&mut self, name: &str, at: u64) {
        self.steps.truncate(self.done);
        self.steps.push(Step { name: name.to_string(), at, changes: Vec::new(), tag: None });
        self.done = self.steps.len();
    }

    /// The task of the next step to undo: `None` when there is none.
    pub fn next_undo_tag(&self) -> Option<Option<String>> {
        self.steps.get(self.done.checked_sub(1)?).map(|s| s.tag.clone())
    }

    /// The task of the next step to do again: `None` when there is none.
    pub fn next_redo_tag(&self) -> Option<Option<String>> {
        self.steps.get(self.done).map(|s| s.tag.clone())
    }

    /// The tasks of the steps from `from` (counted from the first) up to the
    /// last one done or, past it, the steps that would be done again.
    pub fn tags_between(&self, from: usize, to: usize) -> Vec<Option<String>> {
        self.steps.get(from.min(to)..to.max(from).min(self.steps.len())).unwrap_or_default().iter().map(|s| s.tag.clone()).collect()
    }

    /// Whether the next step to undo is a mark.
    pub fn next_undo_is_mark(&self) -> bool {
        self.done.checked_sub(1).and_then(|i| self.steps.get(i)).is_some_and(|s| s.changes.is_empty())
    }

    /// Undo the last step done; its name, or `None` when there is none.
    pub fn undo(&mut self, objects: &mut Objects) -> Option<String> {
        let step = self.steps.get(self.done.checked_sub(1)?)?;
        let mut notes = Vec::with_capacity(step.changes.len());
        for change in step.changes.iter().rev() {
            match change {
                Change::Object { id, before, .. } => objects.set(id, before.clone()),
                Change::Points { scan, before, .. } | Change::Codes { scan, before, .. } => objects.painted.restore(scan, before),
            }
            notes.push(touched_by(change, false));
        }
        let name = step.name.clone();
        for note in notes {
            self.note(note);
        }
        self.done -= 1;
        Some(name)
    }

    /// Do the last undone step again; its name, or `None` when there is none.
    pub fn redo(&mut self, objects: &mut Objects) -> Option<String> {
        let step = self.steps.get(self.done)?;
        let mut notes = Vec::with_capacity(step.changes.len());
        for change in &step.changes {
            match change {
                Change::Object { id, after, .. } => objects.set(id, after.clone()),
                Change::Points { scan, before, code } => {
                    let indices: Vec<u32> = before.iter().map(|(i, _)| *i).collect();
                    objects.painted.set(scan, 0, &indices, *code);
                }
                Change::Codes { scan, after, .. } => objects.painted.restore(scan, after),
            }
            notes.push(touched_by(change, true));
        }
        let name = step.name.clone();
        for note in notes {
            self.note(note);
        }
        self.done += 1;
        Some(name)
    }

    /// Undo steps until only those before `step` are done. Returns how many
    /// were undone.
    pub fn undo_to(&mut self, objects: &mut Objects, step: usize) -> usize {
        let mut undone = 0;
        while self.done > step {
            if self.undo(objects).is_none() {
                break;
            }
            undone += 1;
        }
        undone
    }

    pub fn can_undo(&self) -> bool {
        self.done > 0
    }

    pub fn can_redo(&self) -> bool {
        self.done < self.steps.len()
    }

    /// Every step, oldest first.
    pub fn steps(&self) -> Vec<StepInfo> {
        self.steps.iter().enumerate().map(|(i, s)| StepInfo { name: s.name.clone(), at: s.at, undone: i >= self.done }).collect()
    }
}

#[cfg(test)]
mod journal {
    use super::*;
    use crate::draw::Shape;

    fn line(id: &str) -> Object {
        Object::new(ObjectId(id.into()), id.into(), Shape::Polyline { points: vec![[0.0; 3], [1.0, 0.0, 0.0]] }, None)
    }

    #[test]
    fn every_change_is_noted_done_undone_and_redone() {
        let mut h = History::default();
        let mut objects = Objects::default();
        assert!(h.apply(&mut objects, "Draw", 1, vec![(ObjectId("a".into()), Some(line("a")))]));
        assert_eq!(h.take_journal(), vec![Touched::Object { before: None, after: Some(line("a")) }]);
        assert!(h.take_journal().is_empty(), "read once");
        h.apply_points(&mut objects, "Paint", 2, 3, vec![("scan".into(), 10, vec![1, 4])]);
        assert_eq!(h.take_journal(), vec![Touched::Points { scan: "scan".into(), indices: vec![1, 4], count: 2 }]);
        h.undo(&mut objects);
        h.undo(&mut objects);
        assert_eq!(h.take_journal(), vec![Touched::Points { scan: "scan".into(), indices: vec![1, 4], count: 2 }, Touched::Object { before: Some(line("a")), after: None }], "undoing notes the reverse");
        h.redo(&mut objects);
        assert_eq!(h.take_journal(), vec![Touched::Object { before: None, after: Some(line("a")) }]);
        // A change that changes nothing notes nothing.
        assert!(!h.apply(&mut objects, "Same", 3, vec![(ObjectId("a".into()), Some(line("a")))]));
        assert!(h.take_journal().is_empty());
    }
}
