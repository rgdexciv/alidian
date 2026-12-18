//! The Agents panel: the switch, how much agents may do, who is connected,
//! Stop and Resume, the steps agents took, the recipes, and how to connect.

use super::recipe;
use super::Level;
use crate::panel::{action, button, group, heading, option, row, run, text, toggle, with, Widget};
use crate::session::Session;
use serde_json::{json, Value};

/// Steps the panel shows; the topic keeps more.
const STEPS_SHOWN: usize = 30;

impl Session {
    pub(crate) fn agents_panel(&self) -> Vec<Widget> {
        let a = &self.agents;
        let mut out = vec![toggle("Allow agents", a.settings.allow, run("agents.allow", Value::Null))];
        out.push(Widget::Choice {
            label: "Agents may".into(),
            columns: 0,
            options: Level::ALL.iter().map(|l| option(l.title(), &format!("Agents may: {}", l.title()), a.settings.level == *l, run("agents.level", json!({ "level": l.id() })))).collect(),
        });
        let who = match (a.settings.allow, a.connected.is_empty()) {
            (false, _) => text("Agents are off. Switch them on to let an agent drive this tab.", "dim"),
            (true, true) => text("No agent is connected yet: start one, as How to connect says.", "dim"),
            (true, false) => text(format!("Connected: {}.", a.connected.join(", ")), "plain"),
        };
        out.push(who);
        out.push(row("Watch agents work", vec![toggle("Watch agents work", a.settings.watch, run("agents.watch", Value::Null))]));
        if a.settings.watch {
            out.push(row("Follow with the view", vec![toggle("Follow with the view", a.settings.follow, run("agents.follow", Value::Null))]));
            if self.show.paused && a.settings.follow {
                out.push(text("Following waits: you took the view. Press Follow under the view, or switch following off and on.", "dim"));
            }
        }
        if let Some(busy) = &a.busy {
            out.push(text(busy.clone(), "warn"));
        }
        if a.stopped {
            out.push(text("Stopped: agents can only read their state until you press Resume.", "warn"));
            out.push(button("Resume", "Let agents carry on", run("agents.resume", Value::Null)));
        } else {
            out.push(button("Stop every agent", "Refuse every agent's next call until you resume", run("agents.stop", Value::Null)));
        }

        out.push(heading("Steps"));
        if a.steps.is_empty() {
            out.push(text("No agent has done anything yet.", "dim"));
        } else {
            for row in a.steps.iter().rev().take(STEPS_SHOWN) {
                let when = crate::workflow::metrics::clock_text(row.at, self.work.zone_minutes);
                let tone = match row.ok {
                    Some(false) => "bad",
                    None => "dim",
                    Some(true) => "plain",
                };
                let answer = if row.answer.is_empty() { "…".to_string() } else { row.answer.clone() };
                let said = format!("{when} {}: {} — {answer}", row.agent, row.what);
                // A step that changed something that shows takes you there.
                out.push(match row.focus {
                    Some(_) => Widget::Link { text: said, tone, title: "Show where this happened".into(), run: run("agents.locate", json!({ "step": row.id })) },
                    None => text(said, tone),
                });
            }
            out.push(button("Clear the list", "Clear the list of agents' steps", run("agents.clear", Value::Null)));
        }

        out.push(heading("Recipes"));
        match (&a.recipe_run, &a.recipe_done) {
            (Some(r), _) => {
                out.push(text(format!("Running {}: step {} of {}.", r.recipe.name, r.step + 1, r.recipe.steps.len()), "plain"));
                out.push(button("Cancel the recipe", "Stop before the next step", run("recipe.cancel", Value::Null)));
            }
            (None, Some(done)) => {
                let name = done["name"].as_str().unwrap_or("");
                let (said, tone) = match (done["failed_at"].as_u64(), done["cancelled"].as_bool()) {
                    (_, Some(true)) => (format!("Last: {name} was cancelled."), "dim"),
                    (Some(n), _) => (format!("Last: {name} stopped at step {n}: {}", done["why"].as_str().unwrap_or("")), "bad"),
                    _ => (format!("Last: {name} done."), "dim"),
                };
                out.push(text(said, tone));
            }
            (None, None) => {}
        }
        match &a.recording {
            Some(rec) => {
                let n = rec.steps.len();
                out.push(text(format!("Recording: {n} step{} so far.", if n == 1 { "" } else { "s" }), "warn"));
                if !rec.note.is_empty() {
                    out.push(text(rec.note.trim().to_string(), "dim"));
                }
                out.push(Widget::Field { label: "Keep as".into(), value: String::new(), placeholder: "Name the recipe".into(), live: false, run: with("recipe.record_stop", json!({}), "name") });
                out.push(button("Stop without keeping", "Stop recording and keep nothing", run("recipe.record_cancel", Value::Null)));
            }
            None => out.push(button("Record a recipe", "Keep what you do from now as a recipe", run("recipe.record", Value::Null))),
        }
        let kept: Vec<(recipe::Recipe, bool)> = recipe::builtin().into_iter().map(|r| (r, true)).chain(a.settings.recipes.iter().cloned().map(|r| (r, false))).collect();
        for (r, builtin) in kept {
            let mut items = Vec::new();
            if !r.about.is_empty() {
                items.push(text(r.about.clone(), "plain"));
            }
            let needs = recipe::needs(&r);
            if !r.note.is_empty() {
                items.push(text(r.note.clone(), "dim"));
            }
            if needs.is_empty() {
                items.push(button("Run", &format!("Run {} on the cloud being worked on", r.name), run("recipe.run", json!({ "name": r.name }))));
            } else {
                items.push(text(format!("Needs: {}. An agent gives it, or run it with values from the command list.", needs.join(", ")), "dim"));
            }
            if !builtin {
                items.push(action("Save as file", "save-recipe", json!({ "name": r.name, "file": recipe::file_name(&r.name) }), false));
                items.push(button("Delete", &format!("Delete {}", r.name), run("recipe.delete", json!({ "name": r.name }))));
            }
            out.push(Widget::Card { title: r.name.clone(), testid: "recipe", state: String::new(), items });
        }

        out.push(group(
            "How to connect",
            vec![
                text("1. Put alidian-mcp on this computer.", "plain"),
                action("Download for Windows", "download", json!({ "path": "/downloads/alidian-mcp-windows-x64.exe" }), false),
                action("Download for Linux", "download", json!({ "path": "/downloads/alidian-mcp-linux-x64" }), false),
                text("2. Double-click it and answer Y (or run alidian-mcp install): it puts itself in your programs folder and adds Alidian to Claude Code, Antigravity, Cursor, VS Code, Gemini CLI and Codex.", "plain"),
                text("Or by hand: claude mcp add alidian -- alidian-mcp, or agy mcp add alidian alidian-mcp.", "dim"),
                text("3. Switch on Allow agents above. Agents read and write files only in the Alidian folder of your home folder.", "plain"),
                text(format!("This tab connects to alidian-mcp on port {}. Another port: start alidian-mcp with --port and the same number here.", a.settings.port), "dim"),
                Widget::Field { label: "Port".into(), value: a.settings.port.to_string(), placeholder: "47130".into(), live: false, run: with("agents.allow", json!({}), "port") },
                text("Your browser may ask once whether this site may reach programs on this computer (local network access): allow it, or the tab cannot connect.", "dim"),
                text("Agents on the web (ChatGPT and others): run alidian-mcp --http and give the agent its address through a tunnel you trust.", "dim"),
            ],
        ));
        out
    }

    /// The status line's part while an agent is connected.
    pub(crate) fn agents_status(&self) -> Option<String> {
        let a = &self.agents;
        if !a.settings.allow || a.connected.is_empty() {
            return None;
        }
        let last = a.steps.back().map(|r| format!(" · last: {}", r.what)).unwrap_or_default();
        Some(format!("Agent connected: {}{last}", a.connected.join(", ")))
    }
}
