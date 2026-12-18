//! The project file: drawn objects, measurements and the names of the steps
//! that made them, as JSON. Fields a later version adds are kept as they are
//! and written back, so opening and saving here never loses them.

use super::{History, Object, Objects, Shape};
use crate::annotate::{Geometry, Taxonomy};
use std::collections::BTreeMap;
use crate::measure::{Kind, Measure};
use crate::session::Session;
use serde_json::{json, Value};
use std::collections::HashSet;

pub const PROJECT_VERSION: u64 = 1;

/// Painted points a project may hold in all, one byte each.
const MOST_PAINTED: u64 = 1_000_000_000;

/// No surveyed place is further than this from zero, in metres.
/// The farthest from zero a coordinate may be, in a project and from an agent.
pub(crate) const FARTHEST: f64 = 1e9;

fn usable(p: &[f64; 3]) -> bool {
    p.iter().all(|v| v.is_finite() && v.abs() <= FARTHEST)
}

/// Why an object from a file cannot be drawn, if it cannot.
fn damage(o: &Object) -> Option<&'static str> {
    if o.id.0.trim().is_empty() {
        return Some("it has no id");
    }
    match &o.shape {
        Shape::Polyline { points } if points.len() < 2 => Some("a line needs two corners"),
        Shape::Polygon { points } if points.len() < 3 => Some("a polygon needs three corners"),
        Shape::Polyline { points } | Shape::Polygon { points } if !points.iter().all(usable) => Some("a corner is not a usable number"),
        Shape::Cuboid { center, size, yaw } if !(usable(center) && usable(size) && yaw.is_finite()) => Some("its place or size is not a usable number"),
        Shape::Cuboid { size, .. } if size.iter().any(|v| *v <= 0.0) => Some("a box needs some size in every direction"),
        _ => None,
    }
}

/// The list under `key`, or none when the file has no such field.
fn list(file: &mut serde_json::Map<String, Value>, key: &str, what: &str) -> Result<Vec<Value>, String> {
    match file.remove(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(format!("The project's {what} could not be read.")),
    }
}

impl Session {
    /// Everything drawn and measured, as the text of a `.alidian` file.
    pub fn project_json(&self) -> String {
        let d = &self.drawing;
        let mut out = d.extra.clone();
        let mut history = d.earlier.clone();
        history.extend(d.history.steps().into_iter().filter(|s| !s.undone).map(|s| s.name));
        let measures: Vec<Value> = self.measures.iter().map(|m| json!({ "kind": m.kind.id(), "name": m.name, "points": m.points })).collect();
        out.insert("alidian".into(), json!("project"));
        out.insert("version".into(), json!(PROJECT_VERSION));
        out.insert("objects".into(), serde_json::to_value(d.objects.iter().collect::<Vec<_>>()).unwrap_or_else(|_| json!([])));
        out.insert("measures".into(), Value::Array(measures));
        out.insert("history".into(), json!(history));
        let painted = self.drawing.objects.painted();
        let scans: serde_json::Map<String, Value> = painted.scans.iter().filter(|(_, v)| v.iter().any(|c| *c != 0)).map(|(k, v)| (k.clone(), json!({ "total": v.len(), "runs": crate::annotate::classes::encode(v) }))).collect();
        out.insert("painted".into(), json!({ "codes": painted.codes, "scans": scans }));
        out.insert("labels".into(), json!({ "classes": self.labels.taxonomy.classes, "picked": self.labels.picked, "rules": self.labels.rules, "template": self.labels.template }));
        if !self.georef.list.is_empty() {
            out.insert("georef".into(), json!(self.georef.list));
        }
        if let Some(crs) = self.crs_json() {
            out.insert("crs".into(), crs);
        }
        if !self.analyses.results.is_empty() {
            out.insert("results".into(), self.results_json());
        }
        if let Some(process) = self.process_json() {
            out.insert("process".into(), process);
        }
        let w = &self.work;
        out.insert("work".into(), json!({ "project": self.project_id(), "tasks": w.tasks, "comments": w.comments, "log": w.log }));
        if let Some(p) = &w.package {
            out.insert("package".into(), json!(p));
        }
        Value::Object(out).to_string()
    }

    /// Open a project in place of what is drawn and measured. With `step`,
    /// opening is one step of the history, so Undo brings back what was
    /// there; without, the history starts empty (a project kept in the
    /// browser, restored when the page opens). Every part is checked first:
    /// a damaged file changes nothing.
    pub fn project_load(&mut self, text: &str, step: bool) -> Result<(), String> {
        let Ok(Value::Object(mut file)) = serde_json::from_str::<Value>(text) else {
            return Err("This file could not be read as an Alidian project.".into());
        };
        // A project saved when the program was called Datum says so under that name.
        if file.get("alidian").or_else(|| file.get("datum")).and_then(Value::as_str) != Some("project") {
            return Err("This file is not an Alidian project.".into());
        }
        let version = file.get("version").and_then(Value::as_u64).ok_or("The project does not say which version of Alidian wrote it.")?;

        let mut objects = Vec::new();
        let mut ids = HashSet::new();
        for (n, value) in list(&mut file, "objects", "drawn objects")?.into_iter().enumerate() {
            let o: Object = serde_json::from_value(value).map_err(|_| format!("Drawn object {} in the project could not be read.", n + 1))?;
            if let Some(why) = damage(&o) {
                return Err(format!("{} in the project is damaged: {why}.", o.name));
            }
            if !ids.insert(o.id.clone()) {
                return Err(format!("Two drawn objects in the project have the same id ({}).", o.id.0));
            }
            objects.push(o);
        }
        let mut measures = Vec::new();
        for (n, value) in list(&mut file, "measures", "measurements")?.into_iter().enumerate() {
            let kind = value.get("kind").and_then(Value::as_str).and_then(Kind::parse);
            let points: Option<Vec<[f64; 3]>> = value.get("points").cloned().and_then(|p| serde_json::from_value(p).ok());
            let name = value.get("name").and_then(Value::as_str).unwrap_or("").trim().chars().take(80).collect::<String>();
            match (kind, points) {
                (Some(kind), Some(points)) if points.len() >= kind.needs() && points.iter().all(usable) => measures.push((kind, name, points)),
                _ => return Err(format!("Measurement {} in the project could not be read.", n + 1)),
            }
        }
        let labels = match file.remove("labels") {
            None => None,
            Some(v) => {
                let classes = v.get("classes").cloned().unwrap_or_else(|| json!([]));
                let taxonomy = Taxonomy::from_json(&json!({ "classes": classes }).to_string()).map_err(|e| format!("The project's label list is damaged: {e}"))?;
                let picked: BTreeMap<Geometry, String> = v
                    .get("picked")
                    .and_then(Value::as_object)
                    .map(|m| m.iter().filter_map(|(g, id)| Some((serde_json::from_value::<Geometry>(json!(g)).ok()?, id.as_str()?.to_string()))).filter(|(g, id)| taxonomy.find(id).is_some_and(|c| c.geometry == *g)).collect())
                    .unwrap_or_default();
                let rules = v.get("rules").cloned().and_then(|r| serde_json::from_value::<crate::annotate::validate::RuleSettings>(r).ok()).unwrap_or_default().sanitized();
                let template = v.get("template").cloned().and_then(|t| serde_json::from_value::<crate::annotate::ExportTemplate>(t).ok()).unwrap_or_default();
                Some((taxonomy, picked, rules, template))
            }
        };
        let painted = match file.remove("painted") {
            None => None,
            Some(v) => {
                let codes: Vec<String> = v.get("codes").cloned().and_then(|c| serde_json::from_value(c).ok()).ok_or("The project's painted points could not be read.")?;
                if codes.len() > 255 {
                    return Err("The project paints more than 255 labels.".into());
                }
                let mut scans = BTreeMap::new();
                let mut held = 0u64;
                for (key, scan) in v.get("scans").and_then(Value::as_object).into_iter().flatten() {
                    let total = scan.get("total").and_then(Value::as_u64).ok_or("The project's painted points could not be read.")?;
                    let runs: Vec<(u32, u8)> = scan.get("runs").cloned().and_then(|r| serde_json::from_value(r).ok()).ok_or("The project's painted points could not be read.")?;
                    if runs.iter().any(|(_, code)| usize::from(*code) > codes.len()) {
                        return Err("The project's painted points use a label it does not list.".into());
                    }
                    // A scan with nothing painted needs nothing kept.
                    if runs.iter().all(|(_, code)| *code == 0) {
                        continue;
                    }
                    held += total;
                    if total > MOST_PAINTED || held > MOST_PAINTED {
                        return Err(format!("The project's painted points cover {held} points, more than the {MOST_PAINTED} this page can hold."));
                    }
                    scans.insert(key.clone(), crate::annotate::classes::decode(&runs, total as usize).map_err(|e| format!("The project's painted points are damaged: {e}"))?);
                }
                Some(crate::annotate::classes::PointClasses { codes, scans, rev: 0 })
            }
        };
        let work = match file.remove("work") {
            None => None,
            Some(v) => {
                let damaged = |e: serde_json::Error| format!("The project's tasks could not be read: {e}");
                let tasks: Vec<crate::workflow::WorkTask> = serde_json::from_value(v.get("tasks").cloned().unwrap_or_else(|| json!([]))).map_err(damaged)?;
                // An area must be one: three or more finite corners.
                if let Some(t) = tasks.iter().find(|t| matches!(&t.scope, crate::workflow::Scope::Area { ring } if crate::workflow::Scope::area(ring.clone()).is_err())) {
                    return Err(format!("The project's task {} has an area without three corners.", t.name));
                }
                let comments: Vec<crate::workflow::Comment> = serde_json::from_value(v.get("comments").cloned().unwrap_or_else(|| json!([]))).map_err(damaged)?;
                let log: Vec<crate::workflow::LogEntry> = serde_json::from_value(v.get("log").cloned().unwrap_or_else(|| json!([]))).map_err(damaged)?;
                let project = v.get("project").and_then(Value::as_str).unwrap_or("").to_string();
                Some((project, tasks, comments, log))
            }
        };
        let results = crate::analysis::session::parse_results(file.remove("results"))?;
        let process = Session::process_parse(file.remove("process"));
        let controls: Vec<crate::analysis::georef::Control> = match file.remove("georef") {
            None => Vec::new(),
            Some(v) => serde_json::from_value(v).map_err(|e| format!("The project's control points could not be read: {e}"))?,
        };
        let crs = crate::crs::session::crs_parse(file.remove("crs"))?;
        let package: Option<crate::workflow::Package> = match file.remove("package") {
            None => None,
            Some(p) => Some(serde_json::from_value(p).map_err(|e| format!("The package mark could not be read: {e}"))?),
        };
        // A package of this very file comes back by merging, not by opening over it.
        if let Some(p) = &package {
            if step && self.work.package.is_none() && !self.work.tasks.is_empty() && p.master == self.project_id() {
                let name = self.task(&p.task).map_or("one of its tasks".to_string(), |t| t.name.clone());
                return Err(format!("This is a package of this file's {name}: take it in with \u{201c}Merge returned packages\u{201d} in the Tasks panel, not by opening it."));
            }
        }
        let earlier: Vec<String> = list(&mut file, "history", "history")?.into_iter().filter_map(|v| v.as_str().map(str::to_string)).collect();
        file.remove("alidian");
        file.remove("datum");
        file.remove("version");

        // Everything is checked: now the drawing changes. The project before
        // an open is kept, so undoing the open brings it all back.
        let before = step.then(|| self.project_json());
        self.labels.proposals.clear();
        let (count, measured) = (objects.len(), measures.len());
        let at = self.now();
        let d = &mut self.drawing;
        // Undo steps from before would replay against another project's
        // labels and points: the history starts again from the open.
        d.objects = Objects::default();
        for o in objects {
            let id = o.id.clone();
            d.objects.set(&id, Some(o));
        }
        d.history = History::default();
        if step {
            d.history.mark("Open project", at);
        }
        d.before_open = before;
        let rev = d.objects.painted.rev + 1;
        d.objects.painted = painted.unwrap_or_default();
        d.objects.painted.rev = rev;
        d.selected.clear();
        d.vertices.clear();
        d.draft.clear();
        // Which groups of the list were open, and how far each was listed,
        // belonged to the drawing this one replaces.
        d.listing = Default::default();
        d.extra = file;
        d.earlier = earlier;
        self.measures.clear();
        for (kind, name, points) in measures {
            self.next_measure += 1;
            let mut m = Measure::new(self.next_measure, kind, points);
            m.name = if name.is_empty() { format!("{} {}", kind.title(), self.measures.len() + 1) } else { name };
            self.measures.push(m);
        }
        // Marks are numbered afresh on opening: each control point finds its mark again by place.
        let mut controls = controls;
        for c in controls.iter_mut() {
            c.mark = c.source.and_then(|s| self.measures.iter().find(|m| m.kind == crate::measure::Kind::Point && m.points.first() == Some(&s)).map(|m| m.id));
        }
        self.georef.replace(controls);
        // Before the results: a cloud converted to the project's system makes its grids again after.
        self.crs_replace(crs);
        self.results_replace(results);
        self.agents.process = process;
        let (project, tasks, comments, log) = work.unwrap_or_default();
        self.work.project = project;
        self.work.tasks = tasks;
        self.work.comments = comments;
        self.work.log = log;
        self.work.open = None;
        self.work.conflicts.clear();
        // A package opens on its task.
        if let Some(p) = &package {
            if self.work.tasks.iter().any(|t| t.id == p.task) {
                self.work.open = Some(p.task.clone());
            }
        }
        self.work.package = package;
        if let Some((taxonomy, picked, rules, template)) = labels {
            self.labels.taxonomy = taxonomy;
            self.labels.picked = picked;
            self.labels.rules = rules;
            self.labels.template = template;
            self.labels.editing = None;
        }
        self.touch_all(&["draw", "measure", "labels", "work", "status"]);
        if step {
            self.log("Open project", Vec::new());
        }
        if step {
            let newer = if version > PROJECT_VERSION { " It was saved by a newer Alidian; what this one does not know is kept as it was." } else { "" };
            self.say(&format!("Opened the project: {count} drawn objects and {measured} measurements.{newer}"));
        }
        Ok(())
    }
}
