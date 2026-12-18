//! Agents: AI programs that drive Alidian through `alidian-mcp`. They reach the
//! engine through one entry, `Session::agent`, which refuses everything until
//! the user allows agents, holds each call to the level the user chose and to
//! the command's own documentation, stops at the user's Stop, and lists every
//! step for the user to see. The level is enforced here, in the engine, so a
//! changed or foreign server cannot get past it.

use crate::command_docs::{self, Effect};
use crate::keymap;
use crate::nav::{Button, PointerEvent, PointerKind};
use crate::session::Session;
use crate::ui::TOPICS;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

pub mod process;
pub mod page;
pub mod panel;
pub mod recipe;

/// The local port the page connects to unless the user picks another.
pub const DEFAULT_PORT: u16 = 47130;
/// Steps kept for the Agents panel.
pub const STEPS_KEPT: usize = 200;
/// The largest arguments an agent may send, as JSON.
pub const MOST_ARGS_BYTES: usize = 8 << 20;
/// How deeply an agent's arguments may nest.
pub const MOST_DEPTH: usize = 64;
/// A restore carries a whole project: as large as the link to alidian-mcp carries.
pub const MOST_RESTORE_BYTES: usize = 64 << 20;

/// How large one tool's arguments may be.
fn args_limit(tool: &str) -> usize {
    if tool == "restore" {
        MOST_RESTORE_BYTES
    } else {
        MOST_ARGS_BYTES
    }
}
/// The tools of the engine, as an agent names them.
pub const TOOLS: [&str; 13] = ["state", "commands", "read", "run", "pointer", "key", "answer", "recipes", "look", "save", "open", "checkpoint", "restore"];

pub(crate) const NOT_ALLOWED: &str = "Agents are not allowed in this Alidian tab: the user can switch on Allow agents in the Agents panel.";
pub(crate) const STOPPED: &str = "Stopped by the user in the Agents panel: nothing more is done until they press Resume.";

/// How much agents may do: the user's choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Read, query, look and move the view; change nothing.
    Look,
    /// Everything but what removes, replaces or resets.
    #[default]
    Work,
    /// Everything the user can do.
    Full,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Look, Level::Work, Level::Full];

    pub fn id(self) -> &'static str {
        match self {
            Level::Look => "look",
            Level::Work => "work",
            Level::Full => "full",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Level::Look => "Look only",
            Level::Work => "Work",
            Level::Full => "Full control",
        }
    }

    pub fn parse(id: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.id() == id)
    }

    pub fn allows(self, effect: Effect) -> bool {
        match (self, effect) {
            (_, Effect::View) | (Level::Full, _) => true,
            (Level::Work, Effect::Edit) => true,
            _ => false,
        }
    }
}

/// What the user set for agents, kept with the settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    pub allow: bool,
    pub level: Level,
    pub port: u16,
    /// Recipes the user kept, besides the built-in ones.
    pub recipes: Vec<recipe::Recipe>,
    /// Agents' work is shown as it happens, and the view follows it.
    pub watch: bool,
    pub follow: bool,
}

impl Default for AgentSettings {
    fn default() -> AgentSettings {
        AgentSettings { allow: false, level: Level::Work, port: DEFAULT_PORT, recipes: Vec::new(), watch: true, follow: true }
    }
}

impl AgentSettings {
    pub fn sanitized(self) -> AgentSettings {
        // Recipes that break the rules, or take a built-in name or one kept already, are left out.
        let mut recipes: Vec<recipe::Recipe> = Vec::new();
        for r in self.recipes {
            let taken = recipe::builtin().iter().chain(recipes.iter()).any(|k| k.name.eq_ignore_ascii_case(&r.name));
            if !taken && recipe::validate(&r).is_ok() && recipes.len() < recipe::MOST_KEPT {
                recipes.push(r);
            }
        }
        AgentSettings { port: if self.port >= 1024 { self.port } else { DEFAULT_PORT }, recipes, ..self }
    }
}

/// One thing an agent did, for the Agents panel.
#[derive(Clone, Debug, Serialize)]
pub struct StepRow {
    pub id: u64,
    pub at: u64,
    pub agent: String,
    pub tool: String,
    pub what: String,
    /// `None` while the page is still carrying it out.
    pub ok: Option<bool>,
    pub answer: String,
    /// What is said when the page finishes it well (the engine's words, not the page's).
    #[serde(skip)]
    pub done: String,
    /// Where it worked, as a box in world coordinates, when it changed something that shows.
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub focus: Option<[[f64; 3]; 2]>,
    /// The objects it made or changed, to pulse again when it is located.
    #[serde(skip)]
    pub objects: Vec<crate::draw::ObjectId>,
}

/// Said of a step the page did not finish: its call was cancelled, or the
/// link to alidian-mcp closed, while it was carried out.
pub const ENDED_EARLY: &str = "Ended before the page finished it: cancelled, or the link to alidian-mcp closed.";

/// Agents in the session: the settings, Stop, who is connected, the steps.
#[derive(Clone, Debug, Default)]
pub struct Agents {
    pub settings: AgentSettings,
    pub stopped: bool,
    pub steps: VecDeque<StepRow>,
    pub(crate) next_step: u64,
    pub connected: Vec<String>,
    /// The page says its tab is hidden.
    pub hidden: bool,
    /// Another tab holds alidian-mcp: what it said, said once and shown in the panel.
    pub busy: Option<String>,
    /// The agent whose call is being carried out.
    pub(crate) current: Option<String>,
    /// The processing log.
    pub(crate) process: Vec<process::ProcessEntry>,
    /// How many commands are running inside one another, and the outermost.
    pub(crate) run_depth: u32,
    pub(crate) outer: Option<&'static str>,
    /// Who asked for each analysis still running, and whose result is coming in.
    pub(crate) queued_by: BTreeMap<u32, (String, bool)>,
    pub(crate) acting: Option<(String, bool)>,
    /// The recipe running, how the last one ended, and what is being recorded.
    pub(crate) recipe_run: Option<recipe::Running>,
    pub(crate) recipe_done: Option<Value>,
    pub(crate) recording: Option<recipe::Recording>,
    /// The steps of agents' openings of clouds still under way; and the
    /// clouds agents opened, which an agent may close. A cloud is the agent's
    /// only when the page says which opening it came from, never by its name.
    pub(crate) opening: VecDeque<u64>,
    pub(crate) opened: std::collections::BTreeSet<u32>,
    /// The user (not an agent) has changed this project or opened a file in it:
    /// a tab an agent opened is no longer only the agent's.
    pub(crate) user_changed: bool,
}

/// How deeply a value nests, counted without recursion.
fn depth(v: &Value) -> usize {
    let mut most = 0;
    let mut stack = vec![(v, 1usize)];
    while let Some((v, d)) = stack.pop() {
        most = most.max(d);
        if d > MOST_DEPTH {
            break;
        }
        match v {
            Value::Array(list) => stack.extend(list.iter().map(|x| (x, d + 1))),
            Value::Object(map) => stack.extend(map.values().map(|x| (x, d + 1))),
            _ => {}
        }
    }
    most
}

/// A name an agent gives itself, as kept: trimmed, single spaces, 40 characters at most.
pub(crate) fn clean_name(name: &str) -> String {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    if name.is_empty() {
        "An agent".to_string()
    } else {
        name
    }
}

/// What the caption says an agent is doing when the engine said nothing of its own.
fn caption_of(tool: &str, what: &str) -> String {
    match tool {
        "run" => what.strip_prefix("run ").and_then(crate::command::find).map_or_else(|| what.to_string(), |spec| spec.title.to_string()),
        "pointer" if what.starts_with("drag") => "Drags in the view".into(),
        "pointer" => "Clicks in the view".into(),
        "key" => what.strip_prefix("press ").map_or_else(|| what.to_string(), |k| format!("Presses {k}")),
        "look" => "Looks at the view".into(),
        "save" => what.strip_prefix("save ").map_or_else(|| "Saves".to_string(), |k| format!("Saves the {k}")),
        "open" => "Opens files from the Alidian folder".into(),
        _ => what.to_string(),
    }
}

fn refusal(id: &str, level: Level, effect: Effect) -> String {
    let (does, needs) = match effect {
        Effect::View => ("changes the view", "Look only"),
        Effect::Edit => ("changes the project", "Work"),
        Effect::Destroy => ("removes, replaces or resets something", "Full control"),
    };
    format!("\"{id}\" {does}, which {} does not allow. The user can give agents {needs} in the Agents panel.", level.title())
}

/// A place on the canvas an agent names: screen pixels, or a world place seen in a view.
struct Place {
    x: f32,
    y: f32,
    said: String,
}

impl Session {
    /// One call from an agent: `{"tool", "args", "agent"}`. The reply is
    /// `{"ok": true, "value"}` or `{"ok": false, "error"}`, always with `rev`,
    /// which changes when the project or the clips change.
    pub fn agent(&mut self, request: &Value) -> Value {
        let reply = self.agent_inner(request);
        self.agents.current = None;
        let rev = self.project_rev();
        match reply {
            Ok(value) => json!({ "ok": true, "value": value, "rev": rev }),
            Err(error) => json!({ "ok": false, "error": error, "rev": rev }),
        }
    }

    /// Whether agents may go on: "" when they may, else why not (agents
    /// switched off, or stopped). The page asks before it opens what an
    /// agent sent, and while the bytes arrive.
    pub fn agent_gate(&self) -> String {
        if !self.agents.settings.allow {
            NOT_ALLOWED.into()
        } else if self.agents.stopped {
            STOPPED.into()
        } else {
            String::new()
        }
    }

    /// One call as the page receives it: the tool, its arguments as JSON
    /// text, the agent. Arguments over the tool's limit are refused by their
    /// length, before they are read. The reply, as JSON text.
    pub fn agent_call(&mut self, tool: &str, args: &str, agent: &str) -> String {
        let limit = args_limit(tool);
        let parsed = if args.len() > limit {
            Err(format!("The arguments are too large: at most {} MB.", limit >> 20))
        } else {
            serde_json::from_str::<Value>(args).map_err(|e| format!("The arguments are not JSON: {e}."))
        };
        match parsed {
            Ok(args) => self.agent(&json!({ "tool": tool, "args": args, "agent": agent })).to_string(),
            Err(error) => json!({ "ok": false, "error": error, "rev": self.project_rev() }).to_string(),
        }
    }

    fn agent_inner(&mut self, request: &Value) -> Result<Value, String> {
        let list = TOOLS.join(", ");
        let req = request.as_object().ok_or_else(|| format!("A call is an object naming its \"tool\" ({list}) with its \"args\"."))?;
        let tool = req.get("tool").and_then(Value::as_str).ok_or_else(|| format!("A call names its \"tool\": {list}."))?;
        if !self.agents.settings.allow {
            return Err(NOT_ALLOWED.into());
        }
        if !TOOLS.contains(&tool) {
            return Err(format!("There is no tool \"{tool}\": the tools are {list}."));
        }
        let agent = clean_name(req.get("agent").and_then(Value::as_str).unwrap_or(""));
        let args = req.get("args").cloned().unwrap_or(Value::Null);
        if !(args.is_null() || args.is_object()) {
            return Err("A call's \"args\" are an object of names and values.".into());
        }
        if depth(&args) > MOST_DEPTH {
            return Err(format!("The arguments are nested too deep: at most {MOST_DEPTH} levels."));
        }
        let limit = args_limit(tool);
        if serde_json::to_string(&args).map_or(true, |t| t.len() > limit) {
            return Err(format!("The arguments are too large: at most {} MB.", limit >> 20));
        }
        if self.agents.stopped && tool != "state" {
            return Err(STOPPED.into());
        }
        self.agents.current = Some(agent.clone());
        let quiet = matches!(tool, "state" | "commands" | "read" | "answer" | "recipes" | "checkpoint");
        let begin = self.show_begin();
        let before = self.message.clone();
        let (result, what) = match tool {
            "state" => (Ok(self.agent_state()), String::new()),
            "commands" => (Ok(self.agent_commands(&args)), String::new()),
            "read" => (self.agent_read(&args), String::new()),
            "recipes" => (Ok(json!({ "recipes": self.recipes_json(), "running": self.recipe_state(), "recording": self.recording_state() })), String::new()),
            "answer" => {
                let n = args.get("query").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
                (n.ok_or_else(|| "This needs the \"query\" number query.ask gave.".to_string()).and_then(|n| self.query_state(n)), String::new())
            }
            "run" => {
                let id = args.get("id").and_then(Value::as_str).unwrap_or("");
                (self.agent_run(&args), format!("run {id}"))
            }
            "pointer" => self.agent_pointer(&args),
            "look" => self.agent_look(&args, &agent),
            "save" => self.agent_save(&args, &agent),
            "open" => self.agent_open(&args, &agent),
            "checkpoint" => (Ok(self.agent_checkpoint()), String::new()),
            "restore" => self.agent_restore(&args),
            _ => self.agent_key(&args),
        };
        // Look, save and open list their own step when they start.
        let listed = matches!(tool, "look" | "save" | "open") && result.is_ok();
        let mut step = None;
        if !quiet && !listed {
            let said = if self.message != before { self.message.clone() } else { String::new() };
            let answer = match &result {
                Ok(_) if said.is_empty() => "Done.".to_string(),
                Ok(_) => said,
                Err(why) => why.clone(),
            };
            let n = self.agent_step(&agent, tool, &what);
            self.agent_done(n, result.is_ok(), &answer);
            step = Some(n);
        }
        if listed {
            step = self.agents.steps.back().map(|r| r.id);
        }
        // Shown as it happens: what the call changed, and in the caption what it is doing.
        let job = self.show.pending_job.take();
        if let Some(n) = job.filter(|_| result.is_ok()) {
            if let Some(step) = step {
                self.show.job_steps.insert(n, step);
            }
        }
        self.show_end(&agent, tool, Some(begin), step);
        if !quiet && result.is_ok() {
            let said = step.and_then(|n| self.agents.steps.iter().find(|r| r.id == n)).map(|r| if r.answer.is_empty() || r.answer == "Done." { caption_of(&r.tool, &r.what) } else { r.answer.clone() }).unwrap_or_default();
            self.show_say(&agent, &said, job);
        }
        result
    }

    /// The agent whose call is being carried out, for the processing log.
    pub fn agent_name(&self) -> Option<&str> {
        self.agents.current.as_deref()
    }

    /// Start a step in the list; the page finishes the ones it carries out.
    pub fn agent_step(&mut self, agent: &str, tool: &str, what: &str) -> u64 {
        self.agents.next_step += 1;
        let row = StepRow { id: self.agents.next_step, at: self.wall_ms(), agent: clean_name(agent), tool: tool.to_string(), what: what.chars().take(300).collect(), ok: None, answer: String::new(), done: String::new(), focus: None, objects: Vec::new() };
        self.agents.steps.push_back(row);
        while self.agents.steps.len() > STEPS_KEPT {
            self.agents.steps.pop_front();
        }
        self.touch_all(&["agents", "status"]);
        self.agents.next_step
    }

    /// How a step ended.
    /// The page opened `scene` from the files of the agent's opening `step`.
    pub fn agent_opened(&mut self, step: u64, scene: u32) {
        if self.agents.opening.contains(&step) && self.scene(scene).is_some() {
            self.agents.opened.insert(scene);
            // It materialises from its middle, as the agent's work.
            if let Some(agent) = self.agents.steps.iter().find(|r| r.id == step).map(|r| r.agent.clone()) {
                self.show_opened(&agent, scene);
                let focus = self.scene_box(scene);
                if let (Some((lo, hi)), Some(row)) = (focus, self.agents.steps.iter_mut().find(|r| r.id == step)) {
                    row.focus = Some([lo.to_array(), hi.to_array()]);
                }
            }
        }
    }

    /// How a step ended. With no message, the engine's own words: what the
    /// step does when it went well, else that it ended early.
    pub fn agent_done(&mut self, step: u64, ok: bool, message: &str) {
        if !ok {
            self.agents.opening.retain(|s| *s != step);
        }
        if let Some(row) = self.agents.steps.iter_mut().find(|r| r.id == step) {
            let said = match (message.is_empty(), ok) {
                (false, _) => message,
                (true, true) if !row.done.is_empty() => row.done.as_str(),
                (true, true) => "Done.",
                (true, false) => ENDED_EARLY,
            };
            row.answer = said.chars().take(500).collect();
            row.ok = Some(ok);
            self.touch("agents");
        }
    }

    /// What a step says when the page finishes it well.
    pub(crate) fn step_says(&mut self, step: u64, done: String) {
        if let Some(row) = self.agents.steps.iter_mut().find(|r| r.id == step) {
            row.done = done;
        }
    }

    /// The agents the server says are connected; none when the link closes.
    pub fn agent_connected(&mut self, names: Vec<String>) {
        self.agents.connected = names.into_iter().take(16).map(|n| clean_name(&n)).collect();
        if !self.agents.connected.is_empty() {
            self.agents.busy = None;
        }
        self.touch_all(&["agents", "status"]);
    }

    /// Another tab holds alidian-mcp (the page tries again now and then): said
    /// once, and shown in the panel until this tab is connected.
    pub fn agent_busy(&mut self, text: &str) {
        if self.agents.busy.is_none() {
            let text: String = text.chars().take(300).collect();
            self.say(&text);
            self.agents.busy = Some(text);
            self.touch("agents");
        }
    }

    /// Run a command for the agent whose opening `step` is (control points
    /// the page read from what it sent): logged under that agent's name.
    pub fn agent_run_as(&mut self, step: u64, id: &str, args: &Value) -> Result<Value, String> {
        let agent = self.agents.steps.iter().find(|r| r.id == step && r.tool == "open").map(|r| r.agent.clone()).ok_or("No agent's opening has that step.")?;
        let before = self.agents.acting.replace((agent, true));
        let done = self.run(id, args);
        self.agents.acting = before;
        done
    }

    /// The page says whether its tab is hidden.
    pub fn agent_page(&mut self, hidden: bool) {
        self.agents.hidden = hidden;
        // Nothing is shown to a tab out of sight; what comes after starts afresh.
        if hidden {
            self.show_reset();
        }
        self.touch("agents");
    }

    /// A number that changes whenever the project or the clips change.
    pub fn project_rev(&self) -> u64 {
        // The visit's start time salts it: two visits never share a revision.
        let salt = self.work.epoch_ms.to_bits();
        ["draw", "measure", "labels", "work", "analysis", "clip"].iter().fold(0xcbf2_9ce4_8422_2325u64 ^ salt, |h, t| (h ^ u64::from(self.revision(t))).wrapping_mul(0x0100_0000_01b3))
    }

    fn agent_state(&self) -> Value {
        let scene: Value = serde_json::from_str(&self.snapshot("scene")).unwrap_or(Value::Null);
        let jobs: Value = serde_json::from_str(&self.snapshot("jobs")).unwrap_or(Value::Null);
        let analyses: Vec<Value> = self.analyses.running_list().into_iter().map(|(job, title, progress)| json!({ "job": job, "title": title, "progress": progress })).collect();
        let reading = jobs.as_array().is_some_and(|list| list.iter().any(|j| j["state"] == "reading"));
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "level": self.agents.settings.level.id(),
            "stopped": self.agents.stopped,
            "hidden": self.agents.hidden,
            "clouds": scene["scenes"],
            "jobs": jobs,
            "analyses": analyses,
            "loading": self.loading(),
            "busy": reading || !analyses.is_empty() || self.loading() > 0,
            "message": self.message,
            "recipe": self.recipe_state(),
        })
    }

    fn agent_commands(&self, args: &Value) -> Value {
        let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("");
        let most = args.get("most").and_then(Value::as_u64).unwrap_or(50).clamp(1, 300) as usize;
        command_docs::commands_json(text("search"), text("group"), most)
    }

    fn agent_read(&self, args: &Value) -> Result<Value, String> {
        let topic = args.get("topic").and_then(Value::as_str).unwrap_or("");
        if !TOPICS.contains(&topic) {
            return Err(format!("There is no topic \"{topic}\": the topics are {}.", TOPICS.join(", ")));
        }
        let value: Value = serde_json::from_str(&self.snapshot(topic)).unwrap_or(Value::Null);
        match (topic, args.get("panel").and_then(Value::as_str)) {
            ("panels", Some(panel)) => {
                let list = value.as_array().cloned().unwrap_or_default();
                list.iter().find(|p| p["id"] == panel).cloned().ok_or_else(|| {
                    let ids: Vec<&str> = list.iter().filter_map(|p| p["id"].as_str()).collect();
                    format!("There is no panel \"{panel}\": the panels are {}.", ids.join(", "))
                })
            }
            _ => Ok(value),
        }
    }

    fn agent_run(&mut self, args: &Value) -> Result<Value, String> {
        let id = args.get("id").and_then(Value::as_str).ok_or("This needs the \"id\" of the command to run; the commands tool lists them.")?;
        if id.starts_with("agents.") {
            return Err("An agent cannot change what agents may do: only the user can, in the Agents panel.".into());
        }
        if id == "palette.run" {
            return Err("Agents run commands directly: run the command itself, not the command list's choice.".into());
        }
        let given = args.get("args").cloned().unwrap_or(Value::Null);
        command_docs::check(id, &given)?;
        let (level, effect) = (self.agents.settings.level, self.agent_effect(id, &given));
        if !level.allows(effect) {
            return Err(refusal(id, level, effect));
        }
        let before = self.message.clone();
        let value = self.run(id, &given)?;
        let said = if self.message != before { self.message.clone() } else { String::new() };
        Ok(json!({ "value": value, "said": said }))
    }

    /// What a command an agent runs does, given its arguments: replacing a
    /// recipe the user kept replaces something of theirs (Full control);
    /// closing a cloud the agent opened itself only undoes its own opening.
    fn agent_effect(&self, id: &str, args: &Value) -> Effect {
        let kept = |name: Option<&str>| name.is_some_and(|n| self.agents.settings.recipes.iter().any(|r| r.name.eq_ignore_ascii_case(n.trim())));
        match id {
            "recipe.save" if kept(args.get("recipe").and_then(|r| r.get("name")).and_then(Value::as_str)) => Effect::Destroy,
            "recipe.record_stop" if kept(args.get("name").and_then(Value::as_str)) => Effect::Destroy,
            "scene.close" if args.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).is_some_and(|n| self.agents.opened.contains(&n)) => Effect::Edit,
            // Throwing away the user's recording, or ending their recipe run, is Full control's; an agent's own, Work's.
            "recipe.record_cancel" if self.agents.recording.as_ref().is_some_and(|r| !r.by_agent) => Effect::Destroy,
            "recipe.cancel" if self.agents.recipe_run.as_ref().is_some_and(|r| r.level.is_none()) => Effect::Destroy,
            _ => command_docs::effect(id),
        }
    }

    /// Where an agent's place is on the canvas, in view `view`.
    fn agent_place(&self, at: Option<&Value>, view: usize) -> Result<Place, String> {
        let at = at.filter(|v| v.is_object()).ok_or("A place is {\"x\", \"y\"} in screen pixels, or {\"world\": [x, y, z]}.")?;
        let port = self.viewports().get(view).ok_or_else(|| format!("There is no view {view}."))?;
        let rect = port.rect;
        if let Some(world) = at.get("world") {
            let w = crate::tool::world_point(Some(world), "world")?;
            // The main view follows the camera as it is now; the side views as last drawn.
            let camera = if view == 0 { &self.camera } else { &port.camera };
            let seen = camera.project(self.to_local(w), rect[2] / rect[3].max(1.0)).filter(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v));
            let (u, v) = seen.ok_or_else(|| format!("That place is not in view {view}: frame it first with view.frame, or give screen pixels."))?;
            return Ok(Place { x: rect[0] + u * rect[2], y: rect[1] + v * rect[3], said: format!("{:.2}, {:.2}, {:.2}", w[0], w[1], w[2]) });
        }
        let (x, y) = (at.get("x").and_then(Value::as_f64), at.get("y").and_then(Value::as_f64));
        match (x, y) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => Ok(Place { x: x as f32, y: y as f32, said: format!("{x:.0}, {y:.0} px") }),
            _ => Err("A place is {\"x\", \"y\"} in screen pixels, or {\"world\": [x, y, z]}.".into()),
        }
    }

    fn agent_pointer(&mut self, args: &Value) -> (Result<Value, String>, String) {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("").to_string();
        let what = format!("{action} the pointer");
        let level = self.agents.settings.level;
        if level == crate::agent::Level::Look {
            return (Err(format!("Clicking can change the project, which {} does not allow. The user can give agents Work in the Agents panel.", level.title())), what);
        }
        if !["click", "double", "drag", "down", "move", "up"].contains(&action.as_str()) {
            return (Err("A pointer action is click, double, drag, down, move or up.".into()), what);
        }
        // The view followed the agent's work since it last looked: the action
        // acts on the view the agent saw, so it lands where it would with
        // Watch off; the followed view comes back after.
        let followed = self.show_agent_camera().map(|seen| {
            let kept = (std::mem::replace(&mut self.camera, seen.clone()), self.glide.take());
            (seen, kept)
        });
        let done = self.agent_pointer_act(args, &action);
        if let Some((seen, (camera, glide))) = followed {
            // An action that moved the view itself (the view cube, a double
            // click that frames) is the agent's own move: it stays.
            if self.camera == seen && self.glide.is_none() {
                self.camera = camera;
                self.glide = glide;
            } else {
                self.show.seen = None;
                self.show.moved = false;
            }
            let (w, h) = self.canvas;
            if w > 0.0 && h > 0.0 {
                self.update(w / h, h);
            }
        }
        done
    }

    fn agent_pointer_act(&mut self, args: &Value, action: &str) -> (Result<Value, String>, String) {
        let what = format!("{action} the pointer");
        let (w, h) = self.canvas;
        if w > 0.0 && h > 0.0 {
            self.update(w / h, h);
        }
        let view = args.get("view").and_then(Value::as_u64).unwrap_or(0) as usize;
        let from = match self.agent_place(args.get("at"), view) {
            Ok(p) => p,
            Err(why) => return (Err(why), what),
        };
        let to = if action == "drag" {
            match self.agent_place(args.get("to"), view) {
                Ok(p) => Some(p),
                Err(why) => return (Err(format!("A drag needs where it ends, \"to\". {why}")), what),
            }
        } else {
            None
        };
        let button = match args.get("button").and_then(Value::as_str).unwrap_or("left") {
            "left" => Button::Left,
            "right" => Button::Right,
            "middle" => Button::Middle,
            _ => return (Err("A button is left, right or middle.".into()), what),
        };
        let mut mods = 0u8;
        for m in args.get("mods").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            mods |= match m {
                "ctrl" => keymap::CTRL,
                "alt" => keymap::ALT,
                "shift" => keymap::SHIFT,
                "meta" => keymap::META,
                _ => return (Err("A modifier is ctrl, alt, shift or meta.".into()), what),
            };
        }
        let press = |s: &mut Session, kind: PointerKind, x: f32, y: f32| s.pointer(PointerEvent { kind, x, y, button, mods });
        match action {
            "click" => {
                press(self, PointerKind::Down, from.x, from.y);
                press(self, PointerKind::Up, from.x, from.y);
            }
            "double" => {
                for _ in 0..2 {
                    press(self, PointerKind::Down, from.x, from.y);
                    press(self, PointerKind::Up, from.x, from.y);
                }
            }
            "down" => press(self, PointerKind::Down, from.x, from.y),
            "move" => press(self, PointerKind::Move, from.x, from.y),
            "up" => press(self, PointerKind::Up, from.x, from.y),
            _ => {
                let Some(to) = &to else {
                    return (Err("A drag needs where it ends, \"to\".".into()), what);
                };
                press(self, PointerKind::Down, from.x, from.y);
                for k in 1..=8 {
                    let t = k as f32 / 8.0;
                    press(self, PointerKind::Move, from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
                }
                press(self, PointerKind::Up, to.x, to.y);
            }
        }
        // The agent's pointer goes where it acted, and a click ripples.
        if let Some(agent) = self.agents.current.clone() {
            let (x, y) = to.as_ref().map_or((from.x, from.y), |t| (t.x, t.y));
            self.show_click(&agent, x, y, view);
        }
        let what = match &to {
            Some(to) => format!("drag from {} to {}", from.said, to.said),
            None => format!("{action} at {}", from.said),
        };
        (Ok(json!({ "x": from.x, "y": from.y })), what)
    }

    fn agent_key(&mut self, args: &Value) -> (Result<Value, String>, String) {
        let given = args.get("chord").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let what = format!("press {given}");
        let bad = || format!("\"{given}\" is not a key chord: give one such as F, Ctrl+Z or Shift+Delete.");
        let (body, key) = match given.strip_suffix("++") {
            Some(rest) => (rest.to_string(), "+".to_string()),
            None => match given.rsplit_once('+') {
                Some((mods, key)) => (mods.to_string(), key.to_string()),
                None => (String::new(), given.clone()),
            },
        };
        let mut mods = 0u8;
        for m in body.split('+').map(str::trim).filter(|m| !m.is_empty()) {
            mods |= match m.to_lowercase().as_str() {
                "ctrl" | "control" => keymap::CTRL,
                "alt" | "option" => keymap::ALT,
                "shift" => keymap::SHIFT,
                "meta" | "cmd" | "command" => keymap::META,
                _ => return (Err(bad()), what),
            };
        }
        let mut chars = key.chars();
        let (key, code) = match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphabetic() => (c.to_ascii_lowercase().to_string(), format!("Key{}", c.to_ascii_uppercase())),
            (Some(c), None) if c.is_ascii_digit() => (c.to_string(), format!("Digit{c}")),
            _ if key.eq_ignore_ascii_case("space") => (" ".to_string(), "Space".to_string()),
            _ => (key.clone(), key.clone()),
        };
        let Some(chord) = keymap::chord(&key, &code, mods).filter(|_| !key.is_empty()) else {
            return (Err(bad()), what);
        };
        let what = format!("press {chord}");
        let level = self.agents.settings.level;
        if self.palette.open && chord != "Escape" {
            return (Err("The command list is open: close it with Escape, or run the command itself.".into()), what);
        }
        if self.capturing.is_some() && level != Level::Full {
            return (Err(format!("The Keys panel is waiting for a key to bind, which {} does not allow.", level.title())), what);
        }
        let resolved = self.keymap.resolve(&chord);
        let in_hand = self.tool.is_some() || self.drawing.tool.is_some();
        let effect = match resolved {
            Some(id) if id.starts_with("agents.") || id == "palette.run" => return (Err("That key runs something only the user may do.".into()), what),
            Some(id) => command_docs::effect(id),
            None if in_hand && ["Enter", "Backspace", "Delete"].contains(&chord.as_str()) => Effect::Edit,
            None => Effect::View,
        };
        if !level.allows(effect) || (level == Level::Look && in_hand && chord != "Escape") {
            return (Err(refusal(resolved.unwrap_or(chord.as_str()), level, effect.max_with_tool(in_hand))), what);
        }
        let used = self.key(&key, &code, mods, false);
        (Ok(json!({ "chord": chord, "used": used, "command": resolved })), what)
    }

    /// The agents' own commands, which only the user runs.
    pub(crate) fn agents_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let result = match id {
            "agents.allow" => (|| {
                // A number, or the text of the panel's field.
                let port = match args.get("port") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_u64().or_else(|| v.as_str().and_then(|t| t.trim().parse().ok())).and_then(|p| u16::try_from(p).ok()).filter(|p| *p >= 1024).ok_or("A port is a whole number from 1024 to 65535.")?),
                };
                let on = args.get("on").and_then(Value::as_bool).unwrap_or(if port.is_some() { self.agents.settings.allow } else { !self.agents.settings.allow });
                self.agents.settings.allow = on;
                if let Some(port) = port {
                    self.agents.settings.port = port;
                }
                if !on {
                    self.agents.connected.clear();
                    self.agents.opening.clear();
                    self.agents.busy = None;
                    self.show_reset();
                }
                self.say(if on { "Agents are allowed in this tab." } else { "Agents are switched off." });
                Ok(())
            })(),
            "agents.level" => (|| {
                let level = args.get("level").and_then(Value::as_str).and_then(Level::parse).ok_or("A level is look, work or full.")?;
                self.agents.settings.level = level;
                self.say(&format!("Agents may now: {}.", level.title()));
                Ok(())
            })(),
            "agents.stop" => {
                self.agents.stopped = true;
                self.agents.opening.clear();
                // Analyses an agent asked for and no worker has started are
                // dropped; one already in a worker cannot be interrupted and finishes.
                let agents_jobs: Vec<u32> = self.agents.queued_by.iter().filter(|(_, (_, agent))| *agent).map(|(n, _)| *n).collect();
                for n in self.drop_queued_analyses(&agents_jobs) {
                    self.agents.queued_by.remove(&n);
                }
                // A recipe an agent started ends with them.
                if self.agents.recipe_run.as_ref().is_some_and(|r| r.level.is_some()) {
                    if let Some(run) = self.agents.recipe_run.take() {
                        self.agents.recipe_done = Some(json!({ "name": run.recipe.name, "done": true, "failed_at": Value::Null, "why": Value::Null, "cancelled": true, "of": run.recipe.steps.len() }));
                    }
                }
                self.say("Agents stopped: they can only read their state until you press Resume.");
                Ok(())
            }
            "agents.resume" => {
                self.agents.stopped = false;
                self.say("Agents may carry on.");
                Ok(())
            }
            "agents.clear" => {
                self.agents.steps.clear();
                Ok(())
            }
            _ => return None,
        };
        if result.is_ok() {
            self.touch_all(&["agents", "settings"]);
        }
        Some(result)
    }

    pub(crate) fn agents_snapshot(&self) -> Value {
        let a = &self.agents;
        json!({
            "allow": a.settings.allow,
            "level": a.settings.level.id(),
            "levels": Level::ALL.map(|l| json!({ "id": l.id(), "title": l.title() })),
            "port": a.settings.port,
            "stopped": a.stopped,
            "hidden": a.hidden,
            "busy": a.busy.is_some(),
            "connected": a.connected,
            "steps": a.steps.iter().rev().collect::<Vec<_>>(),
            "last": a.steps.back().map(|r| format!("{}: {}", r.agent, r.what)),
            "recipes": self.recipes_json(),
            "recipe": self.recipe_state(),
            "recording": self.recording_state(),
        })
    }
}

impl Effect {
    /// What a key needs when a tool is in hand: what the tool makes.
    fn max_with_tool(self, in_hand: bool) -> Effect {
        if in_hand && self == Effect::View {
            Effect::Edit
        } else {
            self
        }
    }
}
