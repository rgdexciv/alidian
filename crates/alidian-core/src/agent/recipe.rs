//! Recipes: a pipeline in one call. A recipe is a named list of commands
//! written for "the cloud being worked on": a step that takes a cloud gets
//! the working cloud, and a result made earlier in the run is named by its
//! title (`"$last:DTM"`), so a recipe runs on any file. Values the user gives
//! at the start fill `"$value:name"`. Alidian waits for each step's work before
//! the next, stops at the first failure and says which step failed. What the
//! user does by hand can be recorded as a recipe.

use crate::command_docs::{self, Kind};
use crate::session::Session;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Steps a recipe may have.
pub const MOST_STEPS: usize = 200;
/// Recipes kept, besides the built-in ones.
pub const MOST_KEPT: usize = 64;
/// A recipe is at most this large as JSON, and the recipes kept together at
/// most `MOST_KEPT_BYTES`: they live in the settings the browser keeps,
/// which one huge recipe could stop from being saved.
pub const MOST_RECIPE_BYTES: usize = 64 << 10;
pub const MOST_KEPT_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub run: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub args: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub name: String,
    #[serde(default)]
    pub about: String,
    pub steps: Vec<Step>,
    /// What the recipe could not keep, or what to do before running it.
    #[serde(default)]
    pub note: String,
}

fn step(run: &str, args: Value) -> Step {
    Step { run: run.to_string(), args }
}

/// The recipes Alidian comes with.
pub fn builtin() -> Vec<Recipe> {
    let denoise = || step("analysis.run", json!({ "job": { "kind": "denoise" } }));
    let classify = || step("analysis.run", json!({ "job": { "kind": "classify" } }));
    let dtm = || step("analysis.dtm", json!({ "cell": 1, "fill": 10 }));
    vec![
        Recipe { name: "Clean and classify".into(), about: "Low noise found, then ground, vegetation and buildings classified.".into(), steps: vec![denoise(), classify()], note: String::new() },
        Recipe {
            name: "Topo survey".into(),
            about: "Clean, classify, a DTM of 1 m cells, and contours every metre (heavier every 5).".into(),
            steps: vec![denoise(), classify(), dtm(), step("analysis.contours", json!({ "result": "$last:DTM", "minor": 1, "major": 5 }))],
            note: String::new(),
        },
        Recipe {
            name: "Volumes against a level".into(),
            about: "A DTM, then the volume inside the selected outlines against a level given at the start.".into(),
            steps: vec![dtm(), step("analysis.volume", json!({ "result": "$last:DTM", "level": "$value:level" }))],
            note: "Select the outlines first, and give the level: {\"level\": 100}.".into(),
        },
        Recipe {
            name: "Inspection report".into(),
            about: "The flatness of the floor in the selected outline, and its deviation from the plane fitted in it.".into(),
            steps: vec![step("analysis.flatness", Value::Null), step("analysis.deviation", json!({ "polygon": true, "tolerance": 0.02 }))],
            note: "Select the floor's outline first.".into(),
        },
    ]
}

/// The values a recipe needs at the start: every `"$value:name"` in it.
pub fn needs(recipe: &Recipe) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                if let Some(name) = s.strip_prefix("$value:") {
                    if !out.iter().any(|n| n == name) {
                        out.push(name.to_string());
                    }
                }
            }
            Value::Array(list) => list.iter().for_each(|x| walk(x, out)),
            Value::Object(map) => map.values().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in &recipe.steps {
        walk(&s.args, &mut out);
    }
    out
}

/// A step's arguments with its placeholders replaced by a stand-in of their
/// kind, to hold them to the command's documentation.
fn stand_in(id: &str, args: &Value) -> Value {
    let Some(map) = args.as_object() else {
        return args.clone();
    };
    let mut out = map.clone();
    if let Some(doc) = command_docs::doc(id) {
        for (name, value) in map {
            if value.as_str().is_some_and(|s| s.starts_with('$')) {
                let kind = doc.args.iter().find(|a| a.name == name).map(|a| a.kind);
                let filler = match kind {
                    Some(Kind::Number | Kind::Whole) => json!(1),
                    Some(Kind::Bool) => json!(true),
                    _ => value.clone(),
                };
                out.insert(name.clone(), filler);
            }
        }
    }
    Value::Object(out)
}

fn forbidden(id: &str) -> bool {
    id.starts_with("agents.") || id.starts_with("recipe.") || id == "palette.run"
}

/// Hold a recipe to the rules: a name, 1 to 200 steps, each a command a
/// recipe may run with arguments its documentation accepts.
pub fn validate(recipe: &Recipe) -> Result<(), String> {
    let name = recipe.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err("A recipe needs a name of 1 to 60 characters.".into());
    }
    if recipe.steps.is_empty() || recipe.steps.len() > MOST_STEPS {
        return Err(format!("A recipe has 1 to {MOST_STEPS} steps."));
    }
    if recipe.about.chars().count() > 300 || recipe.note.chars().count() > 300 {
        return Err("A recipe's description and note are 300 characters at most.".into());
    }
    let size = serde_json::to_string(recipe).map_or(usize::MAX, |t| t.len());
    if size > MOST_RECIPE_BYTES {
        return Err(format!("A recipe is at most 64 KB as JSON; this one is {} KB.", size.div_ceil(1024)));
    }
    for (i, s) in recipe.steps.iter().enumerate() {
        let n = i + 1;
        if crate::command::find(&s.run).is_none() {
            return Err(format!("Step {n}: there is no command \"{}\".", s.run));
        }
        if forbidden(&s.run) {
            return Err(format!("Step {n}: a recipe cannot run {}.", s.run));
        }
        if !(s.args.is_null() || s.args.is_object()) {
            return Err(format!("Step {n}: the arguments are an object."));
        }
        command_docs::check(&s.run, &stand_in(&s.run, &s.args)).map_err(|why| format!("Step {n}: {why}"))?;
    }
    Ok(())
}

/// The file a recipe is saved as: its name, with what a file name cannot
/// hold made `_` (as alidian-mcp names the files in its recipes folder).
pub fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_()".contains(c) { c } else { '_' }).collect();
    format!("{}.json", safe.trim())
}

/// A recipe running.
#[derive(Clone, Debug)]
pub(crate) struct Running {
    pub(crate) recipe: Recipe,
    /// The step to run next, or being waited on, counting from 0.
    pub(crate) step: usize,
    pub(crate) waiting: bool,
    pub(crate) scene: u32,
    /// The newest result before the run, and before the step being waited on.
    pub(crate) start_last: u32,
    pub(crate) step_last: u32,
    pub(crate) who: (String, bool),
    /// The level of the agent that started it; none when the user did.
    pub(crate) level: Option<super::Level>,
    pub(crate) values: Map<String, Value>,
}

/// What is being recorded.
#[derive(Clone, Debug, Default)]
pub(crate) struct Recording {
    pub(crate) steps: Vec<Step>,
    pub(crate) note: String,
    /// An agent started it (an agent at Work may throw it away).
    pub(crate) by_agent: bool,
}

impl Session {
    fn find_recipe(&self, name: &str) -> Option<Recipe> {
        let wanted = name.trim();
        builtin().into_iter().chain(self.agents.settings.recipes.iter().cloned()).find(|r| r.name.eq_ignore_ascii_case(wanted))
    }

    /// Keep a recipe with the settings, in place of one of the same name.
    fn keep_recipe(&mut self, recipe: Recipe) -> Result<(), String> {
        validate(&recipe)?;
        let name = recipe.name.trim().to_string();
        if builtin().iter().any(|b| b.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("\"{name}\" is built in: choose another name."));
        }
        let kept = &mut self.agents.settings.recipes;
        let others: usize = kept.iter().filter(|r| !r.name.eq_ignore_ascii_case(&name)).map(|r| serde_json::to_string(r).map_or(0, |t| t.len())).sum();
        if others + serde_json::to_string(&recipe).map_or(0, |t| t.len()) > MOST_KEPT_BYTES {
            return Err("The recipes kept hold at most 1 MB together: delete one first.".into());
        }
        match kept.iter().position(|r| r.name.eq_ignore_ascii_case(&name)) {
            Some(at) => kept[at] = Recipe { name, ..recipe },
            None if kept.len() >= MOST_KEPT => return Err(format!("At most {MOST_KEPT} recipes are kept: delete one first.")),
            None => kept.push(Recipe { name, ..recipe }),
        }
        Ok(())
    }

    /// A recipe as a file holds it (JSON), to keep or take to another computer.
    pub fn recipe_file(&self, name: &str) -> Option<String> {
        self.find_recipe(name).and_then(|r| serde_json::to_string_pretty(&r).ok())
    }

    /// Every recipe, built in first, as the agents topic and agents see them.
    pub(crate) fn recipes_json(&self) -> Value {
        let list = |r: &Recipe, builtin: bool| json!({ "name": r.name, "about": r.about, "note": r.note, "steps": r.steps, "needs": needs(r), "builtin": builtin });
        Value::Array(builtin().iter().map(|r| list(r, true)).chain(self.agents.settings.recipes.iter().map(|r| list(r, false))).collect())
    }

    /// Where the recipe stands: running, or how the last one ended.
    pub(crate) fn recipe_state(&self) -> Value {
        match &self.agents.recipe_run {
            Some(run) => json!({ "name": run.recipe.name, "step": run.step + 1, "of": run.recipe.steps.len(), "waiting": run.waiting, "done": false }),
            None => self.agents.recipe_done.clone().unwrap_or(Value::Null),
        }
    }

    pub(crate) fn recording_state(&self) -> Value {
        match &self.agents.recording {
            Some(r) => json!({ "steps": r.steps.len(), "note": r.note }),
            None => Value::Null,
        }
    }

    /// A step the processing log takes is recorded too, while recording:
    /// without its cloud, and with a result made just before named by its title.
    pub(crate) fn record_step(&mut self, command: &str, args: &Value) {
        if self.agents.recording.is_none() || command.starts_with("result:") || forbidden(command) {
            return;
        }
        let name_result = |s: &Session, v: &Value| -> Value {
            let Some(id) = v.as_u64() else {
                return v.clone();
            };
            let results = &s.analyses.results;
            match results.iter().find(|r| u64::from(r.id) == id) {
                Some(r) if results.iter().rev().find(|x| x.title == r.title).is_some_and(|x| x.id == r.id) => json!(format!("$last:{}", r.title)),
                _ => v.clone(),
            }
        };
        let mut args = args.clone();
        if let Some(map) = args.as_object_mut() {
            map.remove("scene");
            let keys: Vec<String> = map.keys().cloned().collect();
            for k in keys {
                let Some(v) = map.get(&k).cloned() else { continue };
                if k == "result" {
                    map.insert(k, name_result(self, &v));
                } else if let Some(inner) = v.as_object() {
                    let mut inner = inner.clone();
                    if let Some(r) = inner.get("result").cloned() {
                        inner.insert("result".into(), name_result(self, &r));
                    }
                    map.insert(k, Value::Object(inner));
                }
            }
        }
        if let Some(rec) = self.agents.recording.as_mut() {
            if rec.steps.len() < MOST_STEPS {
                rec.steps.push(Step { run: command.to_string(), args });
            } else if !rec.note.contains("200") {
                rec.note.push_str("Only the first 200 steps were recorded. ");
            }
        }
        self.touch("agents");
    }

    /// A brush stroke was made while recording: it cannot be replayed.
    pub(crate) fn record_stroke(&mut self) {
        if let Some(rec) = self.agents.recording.as_mut() {
            if !rec.note.contains("brush") {
                rec.note.push_str("A brush stroke was not recorded: paint with seg.paint to record painting. ");
            }
        }
    }

    fn recipe_end(&mut self, failed_at: Option<usize>, why: Option<String>, cancelled: bool) {
        let Some(run) = self.agents.recipe_run.take() else {
            return;
        };
        let name = run.recipe.name.clone();
        self.agents.recipe_done = Some(json!({ "name": name, "done": true, "failed_at": failed_at, "why": why, "cancelled": cancelled, "of": run.recipe.steps.len() }));
        let said = match (&failed_at, &why, cancelled) {
            (_, _, true) => format!("Recipe {name} cancelled."),
            (Some(n), Some(why), _) => format!("Recipe {name} stopped at step {n}: {why}"),
            _ => format!("Recipe {name} done."),
        };
        self.say(&said);
        self.touch("agents");
    }

    /// The next step of the running recipe, when the last one's work is done.
    /// Called once a frame.
    pub(crate) fn recipe_tick(&mut self) {
        let Some(run) = self.agents.recipe_run.as_ref() else {
            return;
        };
        if run.waiting {
            let reading = self.jobs.iter().any(|j| j.state == crate::ui::JobState::Reading);
            if !self.analyses.running_list().is_empty() || reading {
                return;
            }
            let failed = self.analyses.results.iter().find(|r| r.id > run.step_last && r.failed).map(|r| r.message.clone());
            if let Some(why) = failed {
                let n = run.step + 1;
                return self.recipe_end(Some(n), Some(why), false);
            }
            if let Some(run) = self.agents.recipe_run.as_mut() {
                run.waiting = false;
                run.step += 1;
            }
            self.touch("agents");
        }
        let Some(run) = self.agents.recipe_run.clone() else {
            return;
        };
        let Some(next) = run.recipe.steps.get(run.step).cloned() else {
            return self.recipe_end(None, None, false);
        };
        let n = run.step + 1;
        let args = match self.recipe_args(&run, &next) {
            Ok(args) => args,
            Err(why) => return self.recipe_end(Some(n), Some(why), false),
        };
        if let Err(why) = command_docs::check(&next.run, &args) {
            return self.recipe_end(Some(n), Some(why), false);
        }
        let effect = command_docs::effect(&next.run);
        if let Some(level) = run.level.filter(|l| !l.allows(effect)) {
            return self.recipe_end(Some(n), Some(format!("{} needs more than {} allows agents.", next.run, level.title())), false);
        }
        let last = self.analyses.last_result;
        let before = self.agents.acting.replace(run.who.clone());
        let done = self.run(&next.run, &args);
        // A step run for an agent is shown as its work.
        let job = self.show.pending_job.take();
        if let (true, Ok(_)) = (run.who.1, &done) {
            let title = crate::command::find(&next.run).map_or(next.run.as_str(), |spec| spec.title);
            self.show_say(&run.who.0, &format!("{}: step {n} of {}, {title}", run.recipe.name, run.recipe.steps.len()), job);
        }
        self.show_recipe_step();
        self.agents.acting = before;
        match done {
            Err(why) => self.recipe_end(Some(n), Some(why), false),
            Ok(_) => {
                if let Some(run) = self.agents.recipe_run.as_mut() {
                    run.waiting = true;
                    run.step_last = last;
                }
                self.touch("agents");
            }
        }
    }

    /// A step's arguments for this run: the working cloud where the command
    /// takes one, results by title, values given at the start.
    fn recipe_args(&self, run: &Running, s: &Step) -> Result<Value, String> {
        fn fill(v: &Value, f: &dyn Fn(&str) -> Result<Option<Value>, String>) -> Result<Value, String> {
            Ok(match v {
                Value::String(text) => f(text)?.unwrap_or_else(|| v.clone()),
                Value::Array(list) => Value::Array(list.iter().map(|x| fill(x, f)).collect::<Result<_, _>>()?),
                Value::Object(map) => Value::Object(map.iter().map(|(k, x)| Ok((k.clone(), fill(x, f)?))).collect::<Result<_, String>>()?),
                other => other.clone(),
            })
        }
        let placeholder = |text: &str| -> Result<Option<Value>, String> {
            if let Some(title) = text.strip_prefix("$last:") {
                let found = self.analyses.results.iter().rev().find(|r| r.id > run.start_last && r.title.eq_ignore_ascii_case(title) && !r.failed);
                return found.map(|r| Some(json!(r.id))).ok_or_else(|| format!("No {title} result has been made in this recipe yet."));
            }
            if text == "$last" {
                let found = self.analyses.results.iter().rev().find(|r| r.id > run.start_last && !r.failed);
                return found.map(|r| Some(json!(r.id))).ok_or_else(|| "No result has been made in this recipe yet.".to_string());
            }
            if let Some(name) = text.strip_prefix("$value:") {
                return run.values.get(name).cloned().map(Some).ok_or_else(|| format!("This recipe needs the value \"{name}\"."));
            }
            Ok(None)
        };
        let mut args = fill(&s.args, &placeholder)?;
        if command_docs::known(&s.run, "scene") {
            if !args.is_object() {
                args = json!({});
            }
            if let Some(map) = args.as_object_mut() {
                map.entry("scene").or_insert(json!(run.scene));
            }
        }
        Ok(args)
    }

    /// The recipe commands.
    pub(crate) fn recipe_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let name = || args.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).ok_or("This needs the recipe's \"name\".");
        let result = match id {
            "recipe.run" => (|| {
                if let Some(run) = &self.agents.recipe_run {
                    return Err(format!("A recipe is running ({}): wait for it, or cancel it first.", run.recipe.name));
                }
                let recipe = self.find_recipe(name()?).ok_or("There is no recipe of that name: the agents topic lists them.")?;
                let values = args.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
                let missing: Vec<String> = needs(&recipe).into_iter().filter(|n| !values.contains_key(n)).collect();
                if !missing.is_empty() {
                    return Err(format!("{} needs values for: {}. {}", recipe.name, missing.join(", "), recipe.note));
                }
                let scene = self.analysis_scene(args)?;
                let level = self.agent_name().map(|_| self.agents.settings.level);
                let who = self.process_who();
                let last = self.analyses.last_result;
                self.say(&format!("Recipe {} started: {} steps.", recipe.name, recipe.steps.len()));
                self.agents.recipe_run = Some(Running { recipe, step: 0, waiting: false, scene, start_last: last, step_last: last, who, level, values });
                self.agents.recipe_done = None;
                Ok(())
            })(),
            "recipe.cancel" => match self.agents.recipe_run.is_some() {
                true => {
                    self.recipe_end(None, None, true);
                    Ok(())
                }
                false => Err("No recipe is running.".into()),
            },
            "recipe.record" => match self.agents.recording.is_some() {
                true => Err("A recipe is already being recorded.".into()),
                false => {
                    self.agents.recording = Some(Recording { by_agent: self.agents.current.is_some(), ..Recording::default() });
                    self.say("Recording a recipe: what you change is kept as its steps until you stop recording.");
                    Ok(())
                }
            },
            "recipe.record_stop" => (|| {
                let name = name()?.to_string();
                let rec = self.agents.recording.as_ref().ok_or("Nothing is being recorded.")?;
                if rec.steps.is_empty() {
                    return Err("Nothing was recorded: change something first, or cancel the recording.".into());
                }
                let about = args.get("about").and_then(Value::as_str).unwrap_or("").trim().chars().take(300).collect();
                let recipe = Recipe { name: name.clone(), about, steps: rec.steps.clone(), note: rec.note.trim().chars().take(300).collect() };
                self.keep_recipe(recipe)?;
                self.agents.recording = None;
                self.say(&format!("Recipe {name} kept."));
                Ok(())
            })(),
            "recipe.record_cancel" => {
                self.agents.recording = None;
                Ok(())
            }
            "recipe.save" => (|| {
                let given = args.get("recipe").cloned().ok_or("This needs the \"recipe\": its name and steps.")?;
                let recipe: Recipe = serde_json::from_value(given).map_err(|e| format!("The recipe could not be read: {e}."))?;
                let name = recipe.name.clone();
                self.keep_recipe(recipe)?;
                self.say(&format!("Recipe {name} kept."));
                Ok(())
            })(),
            "recipe.delete" => (|| {
                let name = name()?;
                if builtin().iter().any(|b| b.name.eq_ignore_ascii_case(name)) {
                    return Err(format!("{name} is built in and cannot be deleted."));
                }
                let kept = &mut self.agents.settings.recipes;
                let at = kept.iter().position(|r| r.name.eq_ignore_ascii_case(name)).ok_or("There is no recipe of that name.")?;
                kept.remove(at);
                Ok(())
            })(),
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["agents", "settings"]);
        }
        Some(result)
    }
}
