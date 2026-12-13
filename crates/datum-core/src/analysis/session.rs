//! Analyses in the session: a job is queued for the page to hand to the
//! cloud's worker, the outcome comes back as a result, and parts whose
//! points changed are read again.

use super::{Job, Outcome, Table};
use crate::session::Session;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// What an analysis gave, kept for the Results panel.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AnalysisResult {
    pub id: u32,
    pub scene: u32,
    /// The cloud it ran on, by name.
    pub cloud: String,
    pub job: Job,
    pub title: &'static str,
    pub message: String,
    pub failed: bool,
    pub updated: u64,
    pub undo: Option<u32>,
    pub tables: Vec<Table>,
    pub transform: Option<[f64; 16]>,
}

/// The analyses waiting, running and done.
#[derive(Clone, Debug, Default)]
pub struct Analyses {
    next: u32,
    /// Waiting for the page: job number, scene, the job as JSON.
    queue: Vec<(u32, u32, String)>,
    /// Handed to a worker: job number to its scene and job.
    running: BTreeMap<u32, (u32, Job)>,
    pub results: Vec<AnalysisResult>,
}

impl Session {
    /// The cloud an analysis runs on: the one named, else the first cloud open
    /// that is not a recording's frame.
    fn analysis_scene(&self, args: &Value) -> Result<u32, String> {
        if let Some(scene) = args.get("scene").and_then(Value::as_u64) {
            let scene = u32::try_from(scene).map_err(|_| "There is no such cloud.".to_string())?;
            return self.scene(scene).map(|_| scene).ok_or_else(|| "There is no such cloud.".into());
        }
        let frames: Vec<u32> = self.recording.as_ref().map(|r| r.open.values().copied().collect()).unwrap_or_default();
        self.scenes().map(|(id, _)| id).find(|id| !frames.contains(id)).ok_or_else(|| "Open a cloud to analyse: a file, not a recording's frames.".into())
    }

    pub(crate) fn analysis_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "analysis.run" => (|| {
                let job: Job = args.get("job").cloned().map(serde_json::from_value).transpose().map_err(|_| "There is no such analysis.".to_string())?.ok_or("This needs the \"job\" to run.")?;
                let scene = self.analysis_scene(args)?;
                let spec = serde_json::to_string(&job).map_err(|e| e.to_string())?;
                let a = &mut self.analyses;
                a.next = a.next.wrapping_add(1).max(1);
                let number = a.next;
                a.queue.push((number, scene, spec));
                a.running.insert(number, (scene, job.clone()));
                let name = self.scene(scene).map(|s| s.name.clone()).unwrap_or_default();
                self.say(&format!("{} on {name}: working.", job.title()));
                Ok(())
            })(),
            _ => return None,
        };
        if result.is_ok() {
            self.touch("analysis");
        }
        Some(result)
    }

    /// Analyses for the page to hand to the clouds' workers: job number,
    /// scene, the job as JSON. Each is given once.
    pub fn take_analyses(&mut self) -> Vec<(u32, u32, String)> {
        std::mem::take(&mut self.analyses.queue)
    }

    fn analysis_result(&mut self, job: u32, outcome: Option<Outcome>, failure: Option<&str>) -> Result<(), String> {
        let (scene, spec) = self.analyses.running.remove(&job).ok_or("That analysis is not running.")?;
        let cloud = self.scene(scene).map(|s| s.name.clone()).unwrap_or_else(|| "a closed cloud".into());
        let title = spec.title();
        let outcome = outcome.unwrap_or_default();
        let failed = failure.is_some();
        let message = failure.map_or_else(|| outcome.message.clone(), |why| format!("{title} failed: {why}"));
        let id = self.analyses.results.len() as u32 + 1;
        self.analyses.results.push(AnalysisResult { id, scene, cloud, job: spec, title, message: message.clone(), failed, updated: outcome.updated, undo: outcome.undo, tables: outcome.tables, transform: outcome.transform });
        if outcome.classes_added {
            self.scene_attrs_add(scene, crate::cloud::Attrs::CLASS);
        }
        if !outcome.changed.is_empty() {
            self.drop_parts(scene, &outcome.changed);
        }
        self.say(&message);
        self.touch_all(&["analysis", "status"]);
        Ok(())
    }

    /// An analysis came back from its worker (the outcome as JSON).
    pub fn analysis_done(&mut self, job: u32, outcome: &str) -> Result<(), String> {
        let outcome: Outcome = serde_json::from_str(outcome).map_err(|e| format!("The analysis gave an answer that could not be read: {e}"))?;
        self.analysis_result(job, Some(outcome), None)
    }

    /// An analysis could not be done; why is said.
    pub fn analysis_failed(&mut self, job: u32, why: &str) {
        let _ = self.analysis_result(job, None, Some(why));
    }

    pub(crate) fn analysis_snapshot(&self) -> Value {
        let running: Vec<Value> = self.analyses.running.iter().map(|(job, (scene, spec))| json!({ "job": job, "scene": scene, "title": spec.title() })).collect();
        json!({ "running": running, "results": self.analyses.results })
    }
}
