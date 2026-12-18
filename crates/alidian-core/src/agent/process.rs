//! The processing log: every step that changed the project, with when, who
//! (the user's name, or the agent's) and what (the command, its arguments,
//! what Alidian said). It is saved with the project and printed in the report,
//! so a deliverable shows how it was made and a later agent can read where
//! the last one stopped. Views, layout and selection are not logged; things
//! made with the pointer are logged as the coordinate commands that make
//! them (`measure.add`, `draw.add`).

use crate::session::Session;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Entries kept, the newest.
pub const LOG_KEPT: usize = 2_000;
/// Characters of a command's arguments kept.
pub const ARGS_KEPT: usize = 400;
/// Characters of an answer kept.
pub const ANSWER_KEPT: usize = 300;
/// Commands that log themselves, as what they made.
pub(crate) const SELF_LOGGED: [&str; 5] = ["measure.add", "measure.finish", "draw.add", "draw.finish", "seg.paint"];

/// Whether a command that ran is written in the log: it changed the project,
/// not only the view or the user's own setup (keys, agents, ramps, name,
/// units, how files are read, the point budget, saved layouts).
pub(crate) fn logged(id: &str) -> bool {
    let setup = ["keys.", "agents.", "ramp.", "project."].iter().any(|head| id.starts_with(head)) || (id.starts_with("recipe.") && id != "recipe.run") || matches!(id, "who.set" | "settings.reset" | "units.set" | "import.large_above" | "view.budget" | "layout.save");
    !setup && !SELF_LOGGED.contains(&id) && crate::command_docs::effect(id) != crate::command_docs::Effect::View
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProcessEntry {
    /// Milliseconds since 1970.
    pub at: u64,
    pub who: String,
    /// The step was an agent's.
    pub agent: bool,
    pub command: String,
    /// The arguments as JSON, cut short when long.
    pub args: String,
    pub answer: String,
}

/// Text cut to `most` characters, the cut marked with an ellipsis.
fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        text.to_string()
    } else {
        let mut kept: String = text.chars().take(most.saturating_sub(1)).collect();
        kept.push('…');
        kept
    }
}

impl Session {
    pub fn process_log(&self) -> &[ProcessEntry] {
        &self.agents.process
    }

    /// Who is doing what is being done: an analysis's asker while its result
    /// comes in, else the agent being served, else the user.
    pub(crate) fn process_who(&self) -> (String, bool) {
        if let Some(acting) = &self.agents.acting {
            return acting.clone();
        }
        if let Some(agent) = self.agent_name() {
            return (agent.to_string(), true);
        }
        let name = &self.work.person.name;
        (if name.is_empty() { "Someone".to_string() } else { name.clone() }, false)
    }

    /// Whether what a function made is logged by it: when it was made with
    /// the pointer, or by a command that logs what it makes.
    pub(crate) fn logs_itself(&self) -> bool {
        self.agents.run_depth == 0 || self.agents.outer.is_some_and(|id| SELF_LOGGED.contains(&id))
    }

    /// Add a step to the log.
    pub(crate) fn note_step(&mut self, command: &str, args: &Value, answer: &str) {
        self.record_step(command, args);
        let (who, agent) = self.process_who();
        if !agent {
            self.agents.user_changed = true;
        }
        let args = if args.is_null() { String::new() } else { cut(&args.to_string(), ARGS_KEPT) };
        let entry = ProcessEntry { at: self.wall_ms(), who, agent, command: cut(command, 80), args, answer: cut(answer, ANSWER_KEPT) };
        let log = &mut self.agents.process;
        log.push(entry);
        if log.len() > LOG_KEPT {
            let extra = log.len() - LOG_KEPT;
            log.drain(..extra);
        }
        self.touch("work");
    }

    /// The log as the project file keeps it.
    pub(crate) fn process_json(&self) -> Option<Value> {
        (!self.agents.process.is_empty()).then(|| json!(self.agents.process))
    }

    /// The log a project file holds: entries that cannot be read are left out.
    pub(crate) fn process_parse(v: Option<Value>) -> Vec<ProcessEntry> {
        let list = v.and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let mut kept: Vec<ProcessEntry> = list.into_iter().filter_map(|e| serde_json::from_value(e).ok()).collect();
        if kept.len() > LOG_KEPT {
            let extra = kept.len() - LOG_KEPT;
            kept.drain(..extra);
        }
        for e in &mut kept {
            e.who = cut(&e.who, 40);
            e.command = cut(&e.command, 80);
            e.args = cut(&e.args, ARGS_KEPT);
            e.answer = cut(&e.answer, ANSWER_KEPT);
        }
        kept
    }

    /// The report's section: how the project was made.
    pub(crate) fn process_html(&self) -> String {
        use crate::analysis::track::escape;
        let mut out = String::from("<section><h2>How this was made</h2>");
        if self.agents.process.is_empty() {
            out.push_str("<p>No step has changed the project yet.</p></section>");
            return out;
        }
        out.push_str("<table><tr><th>When</th><th>Who</th><th>What</th><th>Answer</th></tr>");
        for e in &self.agents.process {
            let who = if e.agent { format!("{} (agent)", e.who) } else { e.who.clone() };
            let what = if e.args.is_empty() { e.command.clone() } else { format!("{} {}", e.command, e.args) };
            let when = crate::workflow::metrics::clock_text(e.at, self.work.zone_minutes);
            out.push_str(&format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>", escape(&when), escape(&who), escape(&what), escape(&e.answer)));
        }
        out.push_str("</table></section>");
        out
    }
}
