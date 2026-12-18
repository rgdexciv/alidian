//! Review and rework: comments pinned to an object or a place on the open
//! task, each an issue someone raises and the Annotator resolves; a task
//! goes back with its open issues and is accepted once none are left.

use super::{Comment, IssueKind, Role, TaskId};
use crate::draw::{Object, ObjectId};
use crate::panel::{button, group, labelled, row, run, text, with, Widget};
use crate::session::Session;
use glam::DVec3;
use serde_json::{json, Value};

/// The longest a comment's text may be, in characters.
const LONGEST: usize = 2000;

/// What the Review panel's form holds until the comment is pinned.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub kind: IssueKind,
    pub text: String,
}

impl Session {
    /// The open issues of a task: its comments nobody has resolved.
    pub(crate) fn open_issues(&self, task: &TaskId) -> usize {
        self.work.comments.iter().filter(|c| c.task == *task && c.resolved.is_none()).count()
    }

    fn comment_index(&self, args: &Value) -> Result<usize, String> {
        let id = args.get("id").and_then(Value::as_str).ok_or("This needs the \"id\" of a comment.")?;
        self.work.comments.iter().position(|c| c.id == id).ok_or_else(|| "There is no such comment.".into())
    }

    /// An object as it is on the frame shown.
    fn object_now(&self, id: &ObjectId) -> Option<Object> {
        let o = self.drawing.objects.get(id)?;
        Some(Object { shape: self.shape_now(o).into_owned(), ..o.clone() })
    }

    /// Where a comment is: its object's middle, or its place.
    fn comment_place(&self, c: &Comment) -> Option<DVec3> {
        match &c.object {
            Some(id) => self.object_now(id).map(|o| crate::annotate::validate::middle(&o)).or(c.place.map(DVec3::from)),
            None => c.place.map(DVec3::from),
        }
    }

    fn comment_add(&mut self, args: &Value) -> Result<(), String> {
        let task = self.work.open.clone().ok_or("Open the task the comment is about.")?;
        let kind = match args.get("kind") {
            Some(k) => serde_json::from_value::<IssueKind>(k.clone()).map_err(|_| "An issue is missing_label, wrong_label, geometry, attributes, links or other.".to_string())?,
            None => self.work.draft.kind,
        };
        let given = args.get("text").and_then(Value::as_str).map_or_else(|| self.work.draft.text.clone(), str::to_string);
        let text: String = given.trim().chars().take(LONGEST).collect();
        if text.is_empty() {
            return Err("Write what the issue is.".into());
        }
        // Pinned to the one selected object, else the place marked with the point tool.
        let one: Option<ObjectId> = {
            let mut chosen = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id));
            match (chosen.next(), chosen.next()) {
                (Some(o), None) => Some(o.id.clone()),
                _ => None,
            }
        };
        let (object, place) = match one {
            Some(id) => {
                let middle = self.object_now(&id).map(|now| crate::annotate::validate::middle(&now).to_array());
                (Some(id), middle)
            }
            None => match self.labels.marked {
                Some(m) => (None, Some(m.to_array())),
                None => return Err("Select one object, or mark a place with the point tool (I), to pin the comment to.".into()),
            },
        };
        let person = &self.work.person;
        let author = if person.name.is_empty() { "Someone".to_string() } else { person.name.clone() };
        let comment = Comment { id: self.drawing.ids.next().0, task, author, role: person.role, at: self.wall_ms(), kind, text, object, place, resolved: None };
        self.work.comments.push(comment);
        self.work.draft.text.clear();
        self.log(&format!("Comment: {}", kind.title()), Vec::new());
        Ok(())
    }

    fn comment_resolve(&mut self, args: &Value, resolve: bool) -> Result<(), String> {
        let at = self.comment_index(args)?;
        let role = self.work.person.role;
        let allowed = if resolve { [Role::Annotator, Role::Lead] } else { [Role::Reviewer, Role::Lead] };
        if !allowed.contains(&role) {
            let what = if resolve { "Resolving an issue is for the Annotator or Lead" } else { "Reopening an issue is for the Reviewer or Lead" };
            return Err(format!("{what}; you wear the {} hat.", role.title()));
        }
        let who = if self.work.person.name.is_empty() { "Someone".to_string() } else { self.work.person.name.clone() };
        let now = self.wall_ms();
        let c = self.work.comments.get_mut(at).ok_or("There is no such comment.")?;
        match (resolve, c.resolved.is_some()) {
            (true, true) => return Err("That issue is already resolved.".into()),
            (false, false) => return Err("That issue is open already.".into()),
            (true, false) => c.resolved = Some((who, now)),
            (false, true) => c.resolved = None,
        }
        let what = format!("{} issue: {}", if resolve { "Resolved" } else { "Reopened" }, c.kind.title());
        self.log(&what, Vec::new());
        Ok(())
    }

    fn comment_go(&mut self, args: &Value) -> Result<(), String> {
        let at = self.comment_index(args)?;
        let c = self.work.comments.get(at).cloned().ok_or("There is no such comment.")?;
        if let Some(id) = c.object.clone().filter(|id| self.drawing.objects.get(id).is_some()) {
            return self.validation_go(id, None);
        }
        let place = c.place.ok_or("That comment's object is gone and it had no place.")?;
        let mut to = self.camera.clone();
        to.target = self.to_local(place);
        to.dist = 12.0;
        self.go(to);
        Ok(())
    }

    fn comment_delete(&mut self, args: &Value) -> Result<(), String> {
        let at = self.comment_index(args)?;
        let c = self.work.comments.get(at).ok_or("There is no such comment.")?;
        if self.work.person.role != Role::Lead && c.author != self.work.person.name {
            return Err(format!("Only {} or the Lead deletes that comment.", c.author));
        }
        let kind = c.kind;
        self.work.comments.remove(at);
        self.log(&format!("Deleted comment: {}", kind.title()), Vec::new());
        Ok(())
    }

    pub(crate) fn review_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "review.comment" => self.comment_add(args),
            "review.resolve" => self.comment_resolve(args, true),
            "review.reopen" => self.comment_resolve(args, false),
            "review.go" => self.comment_go(args),
            "review.delete" => self.comment_delete(args),
            "review.draft" => {
                if let Some(t) = args.get("text").and_then(Value::as_str) {
                    self.work.draft.text = t.chars().take(LONGEST).collect();
                }
                if let Some(k) = args.get("kind").and_then(Value::as_str) {
                    if let Some(kind) = IssueKind::ALL.into_iter().find(|i| i.title() == k) {
                        self.work.draft.kind = kind;
                    }
                }
                Ok(())
            }
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["work", "draw", "status"]);
        }
        Some(result)
    }

    /// The Review panel's title: its open issues counted.
    pub(crate) fn review_title(&self) -> String {
        match &self.work.open {
            Some(task) => format!("Review ({})", self.open_issues(task)),
            None => "Review".into(),
        }
    }

    pub(crate) fn review_panel(&self) -> Vec<Widget> {
        let Some(task) = self.open_task() else {
            return vec![text("Open a task to review it: its comments and issues show here.", "dim")];
        };
        let d = &self.work.draft;
        let mut out = vec![
            labelled(Widget::Select { label: "Issue".into(), value: d.kind.title().into(), options: IssueKind::ALL.iter().map(|k| k.title().to_string()).collect(), run: with("review.draft", json!({}), "kind") }),
            labelled(Widget::Field { label: "Comment".into(), value: d.text.clone(), placeholder: "What is wrong, and where".into(), live: true, run: with("review.draft", json!({}), "text") }),
            button("Pin comment", "Pin the comment to the selected object, or to the place marked with the point tool (I)", run("review.comment", Value::Null)),
        ];
        let role = self.work.person.role;
        let mut items = Vec::new();
        for (n, c) in self.work.comments.iter().filter(|c| c.task == task.id).enumerate() {
            let on = c.object.as_ref().and_then(|id| self.drawing.objects.get(id)).map_or(String::new(), |o| format!(" on {}", o.name));
            let state = c.resolved.as_ref().map_or(String::new(), |(who, _)| format!(" (resolved by {who})"));
            let mut actions = vec![button("Go to", "Show where the comment is pinned", run("review.go", json!({ "id": c.id })))];
            match (&c.resolved, role) {
                (None, Role::Annotator | Role::Lead) => actions.push(button("Resolve", "Mark the issue resolved", run("review.resolve", json!({ "id": c.id })))),
                (Some(_), Role::Reviewer | Role::Lead) => actions.push(button("Reopen", "Open the issue again", run("review.reopen", json!({ "id": c.id })))),
                _ => {}
            }
            if role == Role::Lead || c.author == self.work.person.name {
                actions.push(button("Delete", "Delete the comment", run("review.delete", json!({ "id": c.id }))));
            }
            items.push(row(&format!("{}. {}: {}{on}, by {}{state}", n + 1, c.kind.title(), c.text, c.author), actions));
        }
        if items.is_empty() {
            out.push(text("No comments on this task yet.", "dim"));
        } else {
            out.push(group(format!("Comments on {}", task.name), items));
        }
        out
    }

    /// The pins of the open task's comments: where, and whether still open.
    pub(crate) fn comment_pins(&self) -> Vec<(DVec3, bool)> {
        let Some(task) = &self.work.open else {
            return Vec::new();
        };
        self.work.comments.iter().filter(|c| c.task == *task).filter_map(|c| Some((self.comment_place(c)?, c.resolved.is_none()))).collect()
    }
}
