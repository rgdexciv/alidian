//! Task packages and merging them: the Lead sends one task as a file (the
//! whole project, marked with the task, so the rest shows read-only), and
//! merges the files that come back a task at a time. The returned version of
//! a task replaces the main file's version of it: its objects, the points it
//! painted, its record and comments; its log is added. Two different copies
//! of one task wait for the Lead to pick one.

use super::{runs_contains, runs_indices, runs_merge, runs_within, Role, TaskId, TaskState};
use crate::draw::{Object, ObjectId};
use crate::session::Session;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// What marks a project file as a package.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub task: TaskId,
    /// The id of the main file it was sent from.
    pub master: String,
    /// When it was sent, in milliseconds since 1970.
    #[serde(default)]
    pub sent: u64,
}

/// Two or more different copies of one task, waiting for the Lead.
#[derive(Clone, Debug, PartialEq)]
pub struct Conflict {
    pub task: TaskId,
    pub copies: Vec<String>,
}

/// What a returned copy says about itself, for choosing between copies.
pub(crate) fn summary(text: &str, task: &TaskId) -> String {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return "unreadable".into();
    };
    let objects = v["objects"].as_array().map_or(0, |list| list.iter().filter(|o| o["task"] == json!(task)).count());
    let state = v["work"]["tasks"].as_array().and_then(|tasks| tasks.iter().find(|t| t["id"] == json!(task))).and_then(|t| t["state"].as_str()).unwrap_or("to_do").replace('_', " ");
    let who = v["work"]["log"].as_array().and_then(|log| log.iter().rev().find(|e| e["task"] == json!(task))).and_then(|e| e["who"].as_str()).unwrap_or("nobody yet").to_string();
    let s = if objects == 1 { "" } else { "s" };
    format!("{objects} object{s}, {state}, last by {who}")
}

impl Session {
    /// One task as a package: this project marked with the task, for its
    /// annotator to open. The Lead's.
    pub fn package_json(&mut self, task: &str) -> Result<String, String> {
        self.lead_only("Sending a task")?;
        if self.work.package.is_some() {
            return Err("This file is itself a package: tasks are sent from the main file.".into());
        }
        let id = TaskId(task.to_string());
        let name = self.task(&id).map(|t| t.name.clone()).ok_or("There is no such task.")?;
        // The main file keeps when it sent the task: what comes back is measured from it.
        let now = self.wall_ms();
        if let Some(t) = self.work.tasks.iter_mut().find(|t| t.id == id) {
            t.sent_ms = now;
        }
        self.log(&format!("Sent {name}"), Vec::new());
        let mut v: Value = serde_json::from_str(&self.project_json()).map_err(|e| e.to_string())?;
        v["package"] = json!(Package { task: id, master: self.project_id(), sent: self.wall_ms() });
        Ok(v.to_string())
    }

    /// Merge returned packages into this main file, a task at a time. What
    /// was merged, what waits for a choice and what was refused is said.
    pub fn merge_packages(&mut self, texts: &[String]) -> Result<String, String> {
        self.lead_only("Merging packages")?;
        if self.work.package.is_some() {
            return Err("This file is itself a package: merge into the main file.".into());
        }
        let master = self.project_id();
        let mut refused: Vec<String> = Vec::new();
        let mut by_task: BTreeMap<TaskId, Vec<String>> = BTreeMap::new();
        for (i, text) in texts.iter().enumerate() {
            let n = i + 1;
            let Ok(v) = serde_json::from_str::<Value>(text) else {
                refused.push(format!("File {n} could not be read as a project."));
                continue;
            };
            let Some(p) = v.get("package") else {
                refused.push(format!("File {n} is not a package: it is a whole project."));
                continue;
            };
            let Ok(p) = serde_json::from_value::<Package>(p.clone()) else {
                refused.push(format!("File {n} is a damaged package."));
                continue;
            };
            if p.master != master {
                refused.push(format!("File {n} was sent from another main file."));
                continue;
            }
            if self.task(&p.task).is_none() {
                refused.push(format!("File {n} is for a task this main file no longer has."));
                continue;
            }
            let copies = by_task.entry(p.task).or_default();
            if !copies.contains(text) {
                copies.push(text.clone());
            }
        }
        let (mut merged, mut same, mut waiting) = (Vec::new(), Vec::new(), Vec::new());
        for (task, copies) in by_task {
            let name = self.task(&task).map(|t| t.name.clone()).unwrap_or_default();
            match &copies[..] {
                [one] => match self.merge_one(&task, one) {
                    Ok(true) => merged.push(name),
                    Ok(false) => same.push(name),
                    Err(why) => refused.push(why),
                },
                _ => {
                    waiting.push(format!("{name} came back in {} copies: pick one in the Tasks panel", copies.len()));
                    self.work.conflicts.retain(|c| c.task != task);
                    self.work.conflicts.push(Conflict { task, copies });
                }
            }
        }
        if merged.is_empty() && same.is_empty() && waiting.is_empty() {
            return Err(if refused.is_empty() { "No packages were given.".into() } else { refused.join(" ") });
        }
        let mut said = Vec::new();
        if !merged.is_empty() {
            said.push(format!("Merged {}.", merged.join(", ")));
        }
        if !same.is_empty() {
            said.push(format!("{} had nothing new.", same.join(", ")));
        }
        said.extend(waiting.iter().map(|w| format!("{w}.")));
        said.extend(refused);
        let said = said.join(" ");
        self.say(&said);
        self.touch_all(&["work", "draw", "labels", "status"]);
        Ok(said)
    }

    /// Settle a conflict with one of its copies.
    pub(crate) fn merge_pick(&mut self, task: &TaskId, copy: usize) -> Result<(), String> {
        self.lead_only("Merging packages")?;
        let at = self.work.conflicts.iter().position(|c| c.task == *task).ok_or("That task has no copies waiting.")?;
        let text = self.work.conflicts.get(at).and_then(|c| c.copies.get(copy)).cloned().ok_or("There is no such copy.")?;
        self.merge_one(task, &text)?;
        self.work.conflicts.remove(at);
        let name = self.task(task).map(|t| t.name.clone()).unwrap_or_default();
        self.say(&format!("Merged {name}, copy {}.", copy + 1));
        self.touch_all(&["work", "draw", "labels", "status"]);
        Ok(())
    }

    /// Of the given points of a scan, those whose place is loaded here and
    /// lies outside the scope.
    fn points_outside(&self, scan: &str, of: &BTreeSet<u32>, scope: &super::Scope) -> BTreeSet<u32> {
        let mut out = BTreeSet::new();
        if of.is_empty() {
            return out;
        }
        let scenes: Vec<u32> = self.scenes().map(|(id, _)| id).filter(|id| self.scan_key(*id).is_some_and(|(key, _)| key == scan)).collect();
        for key in self.loaded_keys() {
            let (scene_id, _) = crate::session::split_key(key);
            if !scenes.contains(&scene_id) {
                continue;
            }
            let (Some(held), Some(scene)) = (self.node(key), self.scene(scene_id)) else {
                continue;
            };
            let o = scene.tree.origin;
            for (p, index) in held.points.pos.iter().zip(&held.points.index) {
                if of.contains(index) && !scope.contains_xy([o[0] + f64::from(p[0]), o[1] + f64::from(p[1])]) {
                    out.insert(*index);
                }
            }
        }
        out
    }

    /// Put one returned copy of a task in place of the main file's version,
    /// as one undoable step. False when it changed nothing.
    fn merge_one(&mut self, task: &TaskId, text: &str) -> Result<bool, String> {
        let name = self.task(task).map(|t| t.name.clone()).ok_or("That task is gone.")?;
        let mut theirs = Session::new();
        theirs.project_load(text, false).map_err(|e| format!("The package for {name} is damaged: {e}"))?;
        let their_task = theirs.work.tasks.iter().find(|t| t.id == *task).cloned().ok_or_else(|| format!("The package for {name} has lost its task."))?;
        let my_task = self.task(task).cloned().ok_or("That task is gone.")?;
        // A task under review or accepted here is not changed by a package.
        if matches!(my_task.state, TaskState::InReview | TaskState::Accepted) {
            return Err(format!("{name} is {} here; its package was not merged.", my_task.state.title()));
        }
        let sent = my_task.sent_ms;

        // Objects: the main file's of this task out, the package's in. An
        // object the package says is this task's but that another task holds
        // here is left as it is.
        let incoming: Vec<Object> = theirs.drawing.objects.iter().filter(|o| o.task.as_ref() == Some(task)).cloned().collect();
        let coming: BTreeSet<&ObjectId> = incoming.iter().map(|o| &o.id).collect();
        let mut changes: Vec<(ObjectId, Option<Object>)> = self.drawing.objects.iter().filter(|o| o.task.as_ref() == Some(task) && !coming.contains(&o.id)).map(|o| (o.id.clone(), None)).collect();
        for o in &incoming {
            if self.drawing.objects.get(&o.id).is_some_and(|m| m.task.as_ref() != Some(task)) {
                continue;
            }
            changes.push((o.id.clone(), Some(o.clone())));
        }

        // Painted points: the package's codes go to the points this task
        // holds here, and to points nobody has painted that no other task
        // has touched; every other point is left as this file has it. Runs
        // are joined and cut to the scan by their ends, however long.
        let scans: BTreeSet<&String> = my_task.touched.keys().chain(their_task.touched.keys()).collect();
        let others: Vec<&super::WorkTask> = self.work.tasks.iter().filter(|t| t.id != *task).collect();
        let mut points: Vec<(String, usize, Vec<(u32, u8)>)> = Vec::new();
        let mut kept: BTreeMap<String, Vec<[u32; 2]>> = BTreeMap::new();
        for scan in scans {
            let their_list = theirs.drawing.objects.painted().scans.get(scan);
            let my_list = self.drawing.objects.painted().scans.get(scan);
            let total = my_list.or(their_list).map_or(0, Vec::len);
            let mine_runs = runs_within(my_task.touched.get(scan).map_or(&[][..], Vec::as_slice), total);
            let mut runs = mine_runs.clone();
            runs_merge(&mut runs, &runs_within(their_task.touched.get(scan).map_or(&[][..], Vec::as_slice), total));
            // The points that may change and the package's code for each,
            // then those codes in this file's numbering.
            // A frame outside a frames task holds no point the package may paint.
            let in_frames = scan.rsplit_once('#').and_then(|(_, f)| f.parse::<usize>().ok()).is_none_or(|f| my_task.scope.contains_frame(f));
            let mut picked: Vec<(u32, u8)> = Vec::new();
            for index in runs_indices(&runs) {
                if others.iter().any(|t| t.touched.get(scan).is_some_and(|r| runs_contains(r, index))) {
                    continue;
                }
                let ours = runs_contains(&mine_runs, index);
                let code = their_list.and_then(|l| l.get(index as usize)).copied().unwrap_or(0);
                let unpainted = my_list.and_then(|l| l.get(index as usize)).copied().unwrap_or(0) == 0;
                if ours || (unpainted && in_frames && code != 0) {
                    picked.push((index, code));
                }
            }
            if let super::Scope::Area { .. } = &my_task.scope {
                let fresh: BTreeSet<u32> = picked.iter().filter(|(i, _)| !runs_contains(&mine_runs, *i)).map(|(i, _)| *i).collect();
                let outside = self.points_outside(scan, &fresh, &my_task.scope);
                picked.retain(|(i, _)| !outside.contains(i));
            }
            let mut numbering: BTreeMap<u8, u8> = BTreeMap::new();
            let mut codes = Vec::with_capacity(picked.len());
            let mut taken = Vec::with_capacity(picked.len());
            for (index, code) in picked {
                let mine = match numbering.get(&code) {
                    Some(m) => *m,
                    None => {
                        let m = match theirs.drawing.objects.painted().label_of(code) {
                            Some(id) => self.drawing.objects.painted.code_of(id).ok_or("Only 255 labels can be painted in one project.")?,
                            None => 0,
                        };
                        numbering.insert(code, m);
                        m
                    }
                };
                codes.push((index, mine));
                taken.push(index);
            }
            let mut record = mine_runs;
            super::runs_add(&mut record, &taken);
            if !record.is_empty() {
                kept.insert(scan.clone(), record);
            }
            points.push((scan.clone(), total, codes));
        }

        let at = self.now();
        let d = &mut self.drawing;
        let changed = d.history.apply_mixed(&mut d.objects, &format!("Merge {name}"), at, None, changes, points);

        // The task's record as it came back, within what a package may
        // change: its name, area or frames and assignee are the Lead's, and
        // only the states an annotator reaches come back.
        // States move only forward, as an annotator moves them; rework is
        // counted here, not taken; time is at most the time since sending.
        let rank = |s: TaskState| match s {
            TaskState::ToDo | TaskState::Rework => 0,
            TaskState::InProgress => 1,
            _ => 2,
        };
        let state = if matches!(their_task.state, TaskState::InProgress | TaskState::Submitted) && rank(their_task.state) >= rank(my_task.state) { their_task.state } else { my_task.state };
        let reworks = if my_task.state == TaskState::Rework && state != TaskState::Rework { my_task.reworks.saturating_add(1) } else { my_task.reworks };
        let most = if sent == 0 { my_task.active_ms } else { my_task.active_ms.saturating_add(self.wall_ms().saturating_sub(sent)) };
        let active_ms = their_task.active_ms.clamp(my_task.active_ms, most.max(my_task.active_ms));
        let record = super::WorkTask { state, reworks, active_ms, touched: kept, sent_ms: my_task.sent_ms, ..my_task.clone() };
        let record_changed = my_task != record;
        if let Some(slot) = self.work.tasks.iter_mut().find(|t| t.id == *task) {
            *slot = record;
        }
        let their_comments: Vec<_> = theirs.work.comments.iter().filter(|c| c.task == *task).cloned().collect();
        let comments_changed = self.work.comments.iter().filter(|c| c.task == *task).cloned().collect::<Vec<_>>() != their_comments;
        self.work.comments.retain(|c| c.task != *task);
        self.work.comments.extend(their_comments);
        let known: BTreeSet<String> = self.work.log.iter().map(|e| e.id.clone()).collect();
        // Lines of this task only, made under the Annotator's hat: review and
        // leading happen in the main file.
        let fresh: Vec<_> = theirs.work.log.into_iter().filter(|e| e.task.as_ref() == Some(task) && e.role == Role::Annotator && !known.contains(&e.id)).collect();
        let logged = !fresh.is_empty();
        self.work.log.extend(fresh);
        let any = changed || record_changed || comments_changed || logged;
        if any {
            self.log(&format!("Merge {name}"), Vec::new());
        }
        Ok(any)
    }
}
