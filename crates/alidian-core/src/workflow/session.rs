//! The workflow in the session: the hat, the tasks and the one that is open,
//! every change to objects and points checked against the open task and
//! written to the log, the Tasks panel and the status line.

use super::{runs_add, runs_contains, transition, Action, Comment, LogEntry, Person, Role, Scope, TaskId, TaskState, WorkTask};
use crate::draw::{Object, ObjectId};
use crate::panel::{button, group, labelled, option, row, run, text, unless, with, Widget};
use crate::session::Session;
use serde_json::{json, Value};

/// The newest log entries the panels and the topic carry.
pub const LOG_SHOWN: usize = 200;

/// The workflow's state in a session.
#[derive(Clone, Debug, Default)]
pub struct Work {
    pub person: Person,
    pub tasks: Vec<WorkTask>,
    pub open: Option<TaskId>,
    pub comments: Vec<Comment>,
    pub log: Vec<LogEntry>,
    /// The project's own id, which packages point back to.
    pub project: String,
    /// Milliseconds since 1970 when the session's clock read zero, from the page.
    pub epoch_ms: f64,
    /// When someone last did something, on the session clock.
    pub last_input_ms: f64,
    /// Set when this file is a package of one task, sent from a main file.
    pub package: Option<super::Package>,
    /// Tasks that came back in more than one copy, waiting for the Lead.
    pub conflicts: Vec<super::Conflict>,
    /// The stamp of the last send, so each send's is later.
    pub last_sent: u64,
    /// The Review panel's comment, until it is pinned.
    pub draft: super::review::Draft,
    /// The page's time zone, minutes east of UTC, for times shown.
    pub zone_minutes: i32,
    /// Time passed but not yet counted in whole milliseconds.
    pub pending_ms: f64,
}

impl Session {
    /// The project's own id: kept in its file, or made from this session's.
    pub(crate) fn project_id(&self) -> String {
        if self.work.project.is_empty() {
            format!("p{:016x}", self.drawing.ids.prefix())
        } else {
            self.work.project.clone()
        }
    }

    /// Wall-clock time now, in milliseconds since 1970 (session time before the page says).
    pub(crate) fn wall_ms(&self) -> u64 {
        (self.work.epoch_ms + self.clock_ms).max(0.0) as u64
    }

    /// Tell the session the wall-clock time its clock started at.
    pub fn set_epoch(&mut self, ms: f64) {
        if ms.is_finite() && ms > 0.0 {
            self.work.epoch_ms = ms - self.clock_ms;
        }
    }

    pub(crate) fn task(&self, id: &TaskId) -> Option<&WorkTask> {
        self.work.tasks.iter().find(|t| t.id == *id)
    }

    pub(crate) fn open_task(&self) -> Option<&WorkTask> {
        self.work.open.as_ref().and_then(|id| self.task(id))
    }

    fn open_task_mut(&mut self) -> Option<&mut WorkTask> {
        let id = self.work.open.clone()?;
        self.work.tasks.iter_mut().find(|t| t.id == id)
    }

    /// A task's name, or what an object of no task belongs to.
    fn owner_name(&self, owner: Option<&TaskId>) -> String {
        match owner {
            Some(id) => self.task(id).map_or_else(|| "a task this file no longer has".to_string(), |t| t.name.clone()),
            None => "the main file".to_string(),
        }
    }

    /// Whether an object may be changed now: always without tasks, else only
    /// when it belongs to the open task (or to none, with no task open).
    pub(crate) fn editable(&self, o: &Object) -> Result<(), String> {
        if self.work.tasks.is_empty() || o.task == self.work.open {
            return Ok(());
        }
        let owner = self.owner_name(o.task.as_ref());
        Err(match &self.work.open {
            Some(_) if o.task.is_none() => format!("{} belongs to the main file, not to this task; close the task to change it.", o.name),
            _ => format!("{} belongs to {owner}; open that task to change it.", o.name),
        })
    }

    /// Whether the frame shown is one the open task covers.
    fn frame_in_scope(&self) -> Result<(), String> {
        let (Some(task), Some(rec)) = (self.open_task(), &self.recording) else {
            return Ok(());
        };
        if task.scope.contains_frame(rec.current) {
            Ok(())
        } else {
            Err(format!("Frame {} is outside {} ({}).", rec.current + 1, task.name, task.scope.title()))
        }
    }

    /// Whether an object as it would be keeps to the open task: its frame,
    /// and its middle inside the task's area.
    pub(crate) fn in_scope(&self, o: &Object) -> Result<(), String> {
        let Some(task) = self.open_task() else {
            return Ok(());
        };
        if let Some(frame) = o.frame.filter(|f| !task.scope.contains_frame(*f)) {
            return Err(format!("Frame {} is outside {} ({}).", frame + 1, task.name, task.scope.title()));
        }
        let m = crate::annotate::validate::middle(o);
        if !task.scope.contains_xy([m.x, m.y]) {
            return Err(format!("{} is outside {}'s area.", o.name, task.name));
        }
        Ok(())
    }

    /// Whether a place is inside the open task's area (always, for other scopes).
    pub(crate) fn place_in_scope(&self, p: [f64; 3]) -> bool {
        self.open_task().is_none_or(|t| t.scope.contains_xy([p[0], p[1]]))
    }

    /// Change objects as one named step, as every tool does: refused when an
    /// object belongs to another task or would leave the open task's frames
    /// or area; new objects join the open task; the step is logged.
    pub(crate) fn step(&mut self, name: &str, mut changes: Vec<(ObjectId, Option<Object>)>) -> Result<bool, String> {
        self.open_task_takes_edits()?;
        if !self.work.tasks.is_empty() {
            let open = self.work.open.clone();
            for (id, after) in changes.iter_mut() {
                let before = self.drawing.objects.get(id);
                if let Some(b) = before {
                    self.editable(b)?;
                }
                if let Some(o) = after.as_mut() {
                    o.task = before.map_or_else(|| open.clone(), |b| b.task.clone());
                    self.frame_in_scope()?;
                    self.in_scope(o)?;
                }
            }
        }
        let ids: Vec<ObjectId> = changes.iter().take(20).map(|(id, _)| id.clone()).collect();
        let (at, tag) = (self.now(), self.work.open.as_ref().map(|t| t.0.clone()));
        let d = &mut self.drawing;
        let done = d.history.apply_tagged(&mut d.objects, name, at, tag, changes);
        if done {
            self.log(name, ids);
        }
        Ok(done)
    }

    /// Give points one code as one named step (see `History::apply_points`),
    /// recording them as the open task's.
    pub(crate) fn step_points(&mut self, name: &str, code: u8, mut parts: Vec<(String, usize, Vec<u32>)>) -> Result<usize, String> {
        self.open_task_takes_edits()?;
        if !self.work.tasks.is_empty() {
            self.frame_in_scope()?;
            // Points another task painted are that task's: they are left.
            let open = self.work.open.clone();
            let mut left = 0usize;
            for (scan, _, indices) in parts.iter_mut() {
                let before = indices.len();
                indices.retain(|i| !self.work.tasks.iter().any(|t| Some(&t.id) != open.as_ref() && t.touched.get(scan.as_str()).is_some_and(|r| runs_contains(r, *i))));
                left += before - indices.len();
            }
            if left > 0 {
                self.say(&format!("{left} points belong to other tasks and were left."));
            }
        }
        let touched: Vec<(String, Vec<u32>)> = parts.iter().map(|(scan, _, indices)| (scan.clone(), indices.clone())).collect();
        let (at, tag) = (self.now(), self.work.open.as_ref().map(|t| t.0.clone()));
        let d = &mut self.drawing;
        let done = d.history.apply_points_tagged(&mut d.objects, name, at, code, tag, parts);
        if done > 0 {
            if let Some(task) = self.open_task_mut() {
                for (scan, indices) in touched {
                    runs_add(task.touched.entry(scan).or_default(), &indices);
                }
            }
            self.log(name, Vec::new());
        }
        Ok(done)
    }

    /// Refused while the open task is accepted: the Lead reopens it first.
    fn open_task_takes_edits(&self) -> Result<(), String> {
        match self.open_task() {
            Some(t) if t.state == TaskState::Accepted => Err(format!("{} is accepted: the Lead can Reopen it to change it.", t.name)),
            _ => Ok(()),
        }
    }

    /// Whether the next step to undo (or redo) may be taken in the open task.
    pub(crate) fn undo_allowed(&self, redo: bool) -> Result<(), String> {
        if self.work.tasks.is_empty() {
            return Ok(());
        }
        // Undoing an open brings back the whole file before it, whatever is open now.
        if !redo && self.drawing.history.next_undo_is_mark() && self.drawing.before_open.is_some() {
            return Ok(());
        }
        let tag = if redo { self.drawing.history.next_redo_tag() } else { self.drawing.history.next_undo_tag() };
        let Some(tag) = tag else {
            return Ok(());
        };
        let open = self.work.open.as_ref().map(|t| t.0.as_str());
        if tag.as_deref() == open {
            return Ok(());
        }
        let owner = self.owner_name(tag.map(TaskId).as_ref());
        Err(format!("{} would change {owner}'s work; open it to {} there.", if redo { "Redo" } else { "Undo" }, if redo { "redo" } else { "undo" }))
    }

    /// Whether going to undo step `n` (undoing down to it, or doing again up
    /// to it) touches only the open task's steps.
    pub(crate) fn steps_allowed(&self, n: usize) -> Result<(), String> {
        if self.work.tasks.is_empty() {
            return Ok(());
        }
        let done = self.drawing.history.steps().iter().filter(|s| !s.undone).count();
        let open = self.work.open.as_ref().map(|t| t.0.clone());
        match self.drawing.history.tags_between(n, done).into_iter().find(|tag| *tag != open) {
            None => Ok(()),
            Some(tag) => Err(format!("That would change {}'s work; open it to undo there.", self.owner_name(tag.map(TaskId).as_ref()))),
        }
    }

    /// Write a line in the permanent log.
    pub(crate) fn log(&mut self, what: &str, objects: Vec<ObjectId>) {
        let id = self.drawing.ids.next().0;
        let who = if self.work.person.name.is_empty() { "Someone".to_string() } else { self.work.person.name.clone() };
        let entry = LogEntry { id, at: self.wall_ms(), who, role: self.work.person.role, task: self.work.open.clone(), what: what.to_string(), objects };
        self.work.log.push(entry);
        self.touch("work");
    }

    /// The status line's part: the open task, its state and the hat.
    pub(crate) fn work_status(&self) -> String {
        match self.open_task() {
            Some(t) => format!("{} · {} · {}", t.name, t.state.title(), self.work.person.title()),
            None => self.work.person.title(),
        }
    }

    pub(crate) fn work_snapshot(&self) -> Value {
        let from = self.work.log.len().saturating_sub(LOG_SHOWN);
        json!({
            "person": self.work.person,
            // The painted runs stay out: they can be long, and no panel shows them.
            "tasks": self.work.tasks.iter().map(|t| {
                let mut v = json!(t);
                if let Some(m) = v.as_object_mut() {
                    m.remove("touched");
                    m.insert("painted".into(), json!(!t.touched.is_empty()));
                }
                v
            }).collect::<Vec<_>>(),
            "open": self.work.open,
            "status": self.work_status(),
            "log": self.work.log.get(from..).unwrap_or_default(),
            "log_count": self.work.log.len(),
            "comments": self.work.comments,
            "package": self.work.package,
            "conflicts": self.work.conflicts.iter().map(|c| json!({ "task": c.task, "copies": c.summaries })).collect::<Vec<_>>(),
        })
    }

    pub(crate) fn lead_only(&self, what: &str) -> Result<(), String> {
        if self.work.person.role == Role::Lead {
            Ok(())
        } else {
            Err(format!("{what} is for the Lead; you wear the {} hat.", self.work.person.role.title()))
        }
    }

    /// Whether anyone has worked in a task: objects, painted points, comments or a state past To do.
    fn busy(&self, t: &WorkTask) -> bool {
        t.state != TaskState::ToDo || !t.touched.is_empty() || self.drawing.objects.iter().any(|o| o.task.as_ref() == Some(&t.id)) || self.work.comments.iter().any(|c| c.task == t.id)
    }

    /// Put new tasks in place of tasks nobody has worked in.
    fn replace_tasks(&mut self, tasks: Vec<WorkTask>) -> Result<(), String> {
        let busy: Vec<String> = self.work.tasks.iter().filter(|t| self.busy(t)).map(|t| t.name.clone()).collect();
        if !busy.is_empty() {
            return Err(format!("The scene is already split and work has begun in {}; its tasks stay.", busy.join(", ")));
        }
        let count = tasks.len();
        self.work.tasks = tasks;
        self.work.open = None;
        self.log(&format!("Split into {count} tasks"), Vec::new());
        self.say(&format!("{count} tasks. Open one to work in it."));
        Ok(())
    }

    fn new_task(&mut self, name: String, scope: Scope) -> WorkTask {
        // A main file takes an id of its own with its first tasks, so packages
        // can tell it from any other project, even one made in this session.
        if self.work.project.is_empty() {
            self.work.project = format!("p{}", self.drawing.ids.next().0);
        }
        WorkTask::new(TaskId(self.drawing.ids.next().0), name, scope)
    }

    fn split_frames(&mut self, per: usize) -> Result<(), String> {
        self.lead_only("Splitting the scene")?;
        let count = self.recording.as_ref().map(|r| r.len()).filter(|n| *n > 0).ok_or("Splitting by frames needs a recording: open a folder of frames.")?;
        let per = per.clamp(1, 100_000);
        let mut tasks = Vec::new();
        for from in (0..count).step_by(per) {
            let scope = Scope::Frames { from, to: (from + per - 1).min(count - 1) };
            let task = self.new_task(scope.title(), scope);
            tasks.push(task);
        }
        self.replace_tasks(tasks)
    }

    /// The scene's extent on the ground: every open cloud's bounds.
    fn ground_extent(&self) -> Option<([f64; 2], [f64; 2])> {
        let mut lo = [f64::MAX; 2];
        let mut hi = [f64::MIN; 2];
        for (_, scene) in self.scenes() {
            let t = &scene.tree;
            if t.nodes.is_empty() {
                continue;
            }
            for k in 0..2 {
                lo[k] = lo[k].min(t.origin[k] + f64::from(t.min[k]));
                hi[k] = hi[k].max(t.origin[k] + f64::from(t.max[k]));
            }
        }
        (lo[0] <= hi[0] && lo[1] <= hi[1]).then_some((lo, hi))
    }

    fn split_area(&mut self, columns: usize, rows: usize) -> Result<(), String> {
        self.lead_only("Splitting the scene")?;
        let (lo, hi) = self.ground_extent().ok_or("Splitting by area needs a cloud: open one first.")?;
        let (columns, rows) = (columns.clamp(1, 20), rows.clamp(1, 20));
        // A hair beyond the edges, so points on them fall inside.
        let pad = 1e-6 * (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1.0);
        let (lo, hi) = ([lo[0] - pad, lo[1] - pad], [hi[0] + pad, hi[1] + pad]);
        let (w, h) = ((hi[0] - lo[0]) / columns as f64, (hi[1] - lo[1]) / rows as f64);
        let n = columns * rows;
        let mut tasks = Vec::new();
        for r in 0..rows {
            for c in 0..columns {
                let (x0, y0) = (lo[0] + w * c as f64, lo[1] + h * r as f64);
                let scope = Scope::area(vec![[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]])?;
                let k = tasks.len() + 1;
                tasks.push(self.new_task(format!("Area {k} of {n}"), scope));
            }
        }
        self.replace_tasks(tasks)
    }

    fn task_from_polygon(&mut self) -> Result<(), String> {
        self.lead_only("Making a task")?;
        let (ring, name) = {
            let mut chosen = self.drawing.objects.iter().filter(|o| self.drawing.selected.contains(&o.id));
            let (Some(o), None) = (chosen.next(), chosen.next()) else {
                return Err("Select one polygon to make a task of its area.".into());
            };
            let crate::draw::Shape::Polygon { points } = &o.shape else {
                return Err(format!("{} is not a polygon.", o.name));
            };
            (points.iter().map(|p| [p[0], p[1]]).collect::<Vec<[f64; 2]>>(), format!("Area of {}", o.name))
        };
        let scope = Scope::area(ring)?;
        let task = self.new_task(name.clone(), scope);
        self.work.tasks.push(task);
        self.log(&format!("New task {name}"), Vec::new());
        Ok(())
    }

    fn task_id(args: &Value) -> Result<TaskId, String> {
        args.get("id").and_then(Value::as_str).map(|s| TaskId(s.to_string())).ok_or_else(|| "This needs the \"id\" of a task.".to_string())
    }

    fn task_open(&mut self, id: TaskId) -> Result<(), String> {
        let task = self.task(&id).ok_or("There is no such task.")?;
        let (name, first) = (task.name.clone(), match task.scope {
            Scope::Frames { from, .. } => Some(from),
            _ => None,
        });
        self.work.open = Some(id);
        if let (Some(from), Some(rec)) = (first, &self.recording) {
            if !self.open_task().is_some_and(|t| t.scope.contains_frame(rec.current)) {
                self.frame_go(from);
            }
        }
        self.say(&format!("{name} is open: what you make belongs to it."));
        Ok(())
    }

    fn task_act(&mut self, args: &Value) -> Result<(), String> {
        let action: Action = args.get("action").cloned().and_then(|a| serde_json::from_value(a).ok()).ok_or("This needs an \"action\": start, submit, review, accept, reject or reopen.")?;
        let role = self.work.person.role;
        if self.work.package.is_some() && matches!(action, Action::Review | Action::Accept | Action::Reject | Action::Reopen) {
            return Err("Reviewing is done in the main file: save the package and send it back to the Lead.".into());
        }
        let task = self.open_task().ok_or("Open a task first.")?;
        let (from, name, id) = (task.state, task.name.clone(), task.id.clone());
        let to = transition(from, action, role)?;
        let open = self.open_issues(&id);
        if action == Action::Reject && open == 0 {
            return Err("A rejected task goes back with its issues: write them first, in the Review panel.".into());
        }
        if action == Action::Accept && open > 0 {
            let s = if open == 1 { "" } else { "s" };
            return Err(format!("{open} issue{s} still open: resolve or delete them first."));
        }
        if let Some(task) = self.open_task_mut() {
            task.state = to;
            if action == Action::Reject {
                task.rejects += 1;
            }
            if action == Action::Start && from == TaskState::Rework {
                task.reworks += 1;
            }
        }
        self.log(&format!("{} {name}", action.title()), Vec::new());
        self.say(&format!("{name} is {}.", to.title()));
        Ok(())
    }

    pub(crate) fn work_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let text = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_string);
        let count = |k: &str, default: u64| args.get(k).and_then(Value::as_u64).unwrap_or(default) as usize;
        let result = match id {
            "who.set" => (|| {
                // The name stays as it is unless one is given; the hat likewise.
                let name = match text("name") {
                    Some(name) => Person::clean_name(&name)?,
                    None => self.work.person.name.clone(),
                };
                let role: Role = args.get("role").cloned().map(serde_json::from_value).transpose().map_err(|_| "The hat is annotator, reviewer or lead.".to_string())?.unwrap_or(self.work.person.role);
                self.work.person = Person { name, role };
                self.touch("settings");
                Ok(())
            })(),
            "task.split_frames" => self.split_frames(count("per", 10)),
            "task.split_area" => self.split_area(count("columns", 2), count("rows", 2)),
            "task.from_polygon" => self.task_from_polygon(),
            "task.open" | "task.close" if self.work.package.is_some() => {
                let name = self.open_task().map_or("its task".to_string(), |t| t.name.clone());
                Err(format!("This file is a package of {name}: only that task is worked here."))
            }
            "task.open" => Self::task_id(args).and_then(|t| self.task_open(t)),
            "task.close" => {
                self.work.open = None;
                Ok(())
            }
            "task.act" => self.task_act(args),
            "task.assign" | "task.rename" => (|| {
                self.lead_only(if id == "task.assign" { "Assigning tasks" } else { "Renaming tasks" })?;
                let tid = Self::task_id(args)?;
                let name = text("name").unwrap_or_default();
                let task = self.work.tasks.iter_mut().find(|t| t.id == tid).ok_or("There is no such task.")?;
                if id == "task.assign" {
                    task.assignee = Person::clean_name(&name).ok();
                } else {
                    task.name = Person::clean_name(&name).map_err(|_| "A task needs a name.".to_string())?;
                }
                Ok(())
            })(),
            "task.merge_pick" => (|| {
                let task = args.get("task").and_then(Value::as_str).map(|t| TaskId(t.to_string())).ok_or("This needs the \"task\" whose copy to use.")?;
                let copy = args.get("copy").and_then(Value::as_u64).ok_or("This needs the \"copy\" to use, counting from 0.")? as usize;
                self.merge_pick(&task, copy)
            })(),
            "task.delete" => (|| {
                self.lead_only("Deleting tasks")?;
                let tid = Self::task_id(args)?;
                let task = self.task(&tid).ok_or("There is no such task.")?;
                if self.busy(task) {
                    return Err(format!("Work has begun in {}; it stays.", task.name));
                }
                self.work.tasks.retain(|t| t.id != tid);
                if self.work.open.as_ref() == Some(&tid) {
                    self.work.open = None;
                }
                Ok(())
            })(),
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["work", "draw", "status"]);
        }
        Some(result)
    }

    /// The Tasks panel.
    pub(crate) fn tasks_panel(&self) -> Vec<Widget> {
        let w = &self.work;
        let p = &w.person;
        let mut out = vec![
            labelled(Widget::Field { label: "Your name".into(), value: p.name.clone(), placeholder: String::new(), live: false, run: with("who.set", json!({ "role": p.role }), "name") }),
            Widget::Choice { label: "Hat".into(), columns: 3, options: Role::ALL.iter().map(|r| option(r.title(), &format!("Work as the {}", r.title()), p.role == *r, run("who.set", json!({ "role": r })))).collect() },
        ];
        if w.tasks.is_empty() {
            out.push(text("No tasks yet: the scene is one piece of work. The Lead can split it.", "dim"));
        } else {
            let items: Vec<Widget> = w
                .tasks
                .iter()
                .take(500)
                .map(|t| {
                    let who = t.assignee.as_deref().map_or(String::new(), |a| format!(" · {a}"));
                    Widget::Button { label: format!("{} · {}{who}", t.name, t.state.title()), title: format!("Open {} ({})", t.name, t.scope.title()), pressed: Some(w.open.as_ref() == Some(&t.id)), disabled: false, primary: false, run: run("task.open", json!({ "id": t.id })) }
                })
                .collect();
            out.push(group(format!("Tasks ({})", w.tasks.len()), items));
        }
        if let Some(t) = self.open_task() {
            let mut items = vec![text(format!("{} · {}", t.scope.title(), t.state.title()), "dim")];
            for action in Action::ALL {
                if transition(t.state, action, p.role).is_ok() {
                    items.push(button(action.title(), &format!("{} {}", action.title(), t.name), run("task.act", json!({ "action": action }))));
                }
            }
            items.push(button("Close task", "Close the task: what you make then belongs to the main file", run("task.close", Value::Null)));
            if p.role == Role::Lead {
                items.push(labelled(Widget::Field { label: "Assigned to".into(), value: t.assignee.clone().unwrap_or_default(), placeholder: String::new(), live: false, run: with("task.assign", json!({ "id": t.id }), "name") }));
                if w.package.is_none() {
                    items.push(crate::panel::action("Send as a package", "save-package", json!({ "task": t.id, "file": format!("{}.alidian", t.name) }), false));
                }
            }
            out.push(group(t.name.clone(), items));
        }
        if let Some(pkg) = &w.package {
            let name = self.task(&pkg.task).map_or("its task", |t| t.name.as_str());
            out.push(text(format!("This file is a package of {name}: work in it, then save the project and send the file back to the Lead."), "dim"));
        } else if p.role == Role::Lead && !w.tasks.is_empty() {
            out.push(crate::panel::action("Merge returned packages", "merge-packages", Value::Null, false));
        }
        for c in &w.conflicts {
            let name = self.task(&c.task).map_or("A task", |t| t.name.as_str());
            let items = c.summaries.iter().enumerate().map(|(i, said)| row(&format!("Copy {}: {said}", i + 1), vec![button("Use this one", &format!("Merge copy {} of {name}", i + 1), run("task.merge_pick", json!({ "task": c.task, "copy": i })))])).collect();
            out.push(group(format!("{name} came back twice"), items));
        }
        if p.role == Role::Lead && w.package.is_none() {
            let frames = self.recording.is_some();
            let one_polygon = self.drawing.selected.len() == 1 && self.drawing.objects.iter().any(|o| self.drawing.selected.contains(&o.id) && matches!(o.shape, crate::draw::Shape::Polygon { .. }));
            out.push(group(
                "Split the scene",
                vec![
                    row("By frames", [10, 50, 100].iter().map(|n| unless(button(&n.to_string(), &format!("A task for every {n} frames"), run("task.split_frames", json!({ "per": n }))), !frames)).collect()),
                    row("By area", [(2, 2), (3, 3), (4, 4)].iter().map(|(c, r)| button(&format!("{c} × {r}"), &format!("Split the ground into {c} by {r} tasks"), run("task.split_area", json!({ "columns": c, "rows": r })))).collect()),
                    unless(button("Task from the selected polygon", "Make a task of the selected polygon's area", run("task.from_polygon", Value::Null)), !one_polygon),
                ],
            ));
        }
        out
    }
}
