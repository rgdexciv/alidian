//! `datum-mcp install`: registers the server with every agent found on this
//! computer, changing only its own entry and keeping a copy of any file it
//! edits beside it (once). `uninstall` takes the entries out again.

use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// What install works with: where things are, and how to run a program.
pub struct Env<'a> {
    pub home: PathBuf,
    /// The user's settings folder (%APPDATA%, ~/Library/Application Support, ~/.config).
    pub config_dir: PathBuf,
    /// This program, as agents should start it.
    pub exe: PathBuf,
    /// Whether a program is on the PATH.
    pub has: Box<dyn Fn(&str) -> bool + 'a>,
    /// Run a program with arguments; its output, or why it failed.
    pub run: Box<dyn Fn(&str, &[String]) -> Result<String, String> + 'a>,
}

#[derive(Debug)]
pub struct Outcome {
    pub agent: &'static str,
    pub changed: bool,
    pub said: String,
}

/// The agents, by the names `--only` takes.
pub const AGENTS: [&str; 6] = ["claude", "agy", "cursor", "vscode", "gemini", "codex"];

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let tails: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat", ""] } else { &[""] };
    std::env::split_paths(&path).find_map(|dir| tails.iter().map(|t| dir.join(format!("{name}{t}"))).find(|p| p.is_file()))
}

impl Env<'static> {
    /// This computer.
    pub fn here(exe: PathBuf) -> Env<'static> {
        Env {
            home: crate::config::home_dir().unwrap_or_else(|| PathBuf::from(".")),
            config_dir: crate::config::config_dir().unwrap_or_else(|| PathBuf::from(".")),
            exe,
            has: Box::new(|name| find_on_path(name).is_some()),
            run: Box::new(|program, args| {
                let path = find_on_path(program).ok_or_else(|| format!("{program} is not on the PATH."))?;
                let script = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
                let mut command = if script {
                    let mut c = std::process::Command::new("cmd");
                    c.arg("/C").arg(&path);
                    c
                } else {
                    std::process::Command::new(&path)
                };
                let out = command.args(args).output().map_err(|e| format!("{program} could not be run: {e}."))?;
                let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
                if out.status.success() {
                    Ok(text)
                } else {
                    Err(text.trim().to_string())
                }
            }),
        }
    }
}

fn outcome(agent: &'static str, changed: bool, said: impl Into<String>) -> Outcome {
    Outcome { agent, changed, said: said.into() }
}

fn backup_once(file: &Path) {
    let backup = PathBuf::from(format!("{}.datum-backup", file.display()));
    if file.exists() && !backup.exists() {
        let _ = fs::copy(file, backup);
    }
}

/// Set (or with `None`, remove) `top.datum` in a JSON config file.
fn json_entry(agent: &'static str, file: &Path, top: &str, entry: Option<Value>) -> Outcome {
    let mut doc = match fs::read_to_string(file) {
        Ok(text) if text.trim().is_empty() => json!({}),
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(v) if v.is_object() => v,
            _ => return outcome(agent, false, format!("{} could not be read as JSON, so it was left alone: add datum to it by hand.", file.display())),
        },
        Err(_) if entry.is_none() => return outcome(agent, false, "nothing to take out."),
        Err(_) => json!({}),
    };
    let servers = doc.as_object_mut().map(|d| d.entry(top).or_insert_with(|| json!({})));
    let Some(servers) = servers.and_then(Value::as_object_mut) else {
        return outcome(agent, false, format!("{}'s \"{top}\" is not an object, so it was left alone.", file.display()));
    };
    let now = servers.get("datum").cloned();
    if now == entry {
        return outcome(agent, false, if entry.is_some() { "already set up." } else { "nothing to take out." });
    }
    match &entry {
        Some(e) => {
            servers.insert("datum".into(), e.clone());
        }
        None => {
            servers.remove("datum");
        }
    }
    backup_once(file);
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    match fs::write(file, serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n") {
        Ok(()) => outcome(agent, true, format!("{} {}.", if entry.is_some() { "datum added to" } else { "datum taken out of" }, file.display())),
        Err(e) => outcome(agent, false, format!("{} could not be written: {e}.", file.display())),
    }
}

fn toml_string(s: &str) -> String {
    if s.contains('\'') || s.contains('\n') {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        format!("'{s}'")
    }
}

/// Set (or remove) the `[mcp_servers.datum]` section of Codex's config.
fn codex_entry(file: &Path, exe: Option<&Path>) -> Outcome {
    let text = fs::read_to_string(file).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if let Some(start) = lines.iter().position(|l| l.trim() == "[mcp_servers.datum]") {
        let end = lines.iter().skip(start + 1).position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |k| start + 1 + k);
        lines.drain(start..end);
        while lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.pop();
        }
    }
    if let Some(exe) = exe {
        if !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push("[mcp_servers.datum]".into());
        lines.push(format!("command = {}", toml_string(&exe.display().to_string())));
        lines.push("args = []".into());
    }
    let mut new = lines.join("\n");
    if !new.is_empty() {
        new.push('\n');
    }
    if new == text {
        return outcome("Codex", false, if exe.is_some() { "already set up." } else { "nothing to take out." });
    }
    backup_once(file);
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    match fs::write(file, new) {
        Ok(()) => outcome("Codex", true, format!("{} {}.", if exe.is_some() { "datum added to" } else { "datum taken out of" }, file.display())),
        Err(e) => outcome("Codex", false, format!("{} could not be written: {e}.", file.display())),
    }
}

fn wanted(only: &[String], id: &str) -> bool {
    only.is_empty() || only.iter().any(|o| o.eq_ignore_ascii_case(id))
}

fn work(env: &Env, only: &[String], add: bool) -> Vec<Outcome> {
    let exe = env.exe.display().to_string();
    let mut out = Vec::new();
    if wanted(only, "claude") {
        out.push(if !(env.has)("claude") {
            outcome("Claude Code", false, "not found on this computer.")
        } else if add {
            if (env.run)("claude", &["mcp".into(), "get".into(), "datum".into()]).is_ok() {
                outcome("Claude Code", false, "already set up.")
            } else {
                match (env.run)("claude", &["mcp".into(), "add".into(), "--scope".into(), "user".into(), "datum".into(), "--".into(), exe.clone()]) {
                    Ok(_) => outcome("Claude Code", true, "datum added (claude mcp add)."),
                    Err(why) => outcome("Claude Code", false, format!("claude mcp add failed: {why}")),
                }
            }
        } else {
            match (env.run)("claude", &["mcp".into(), "remove".into(), "--scope".into(), "user".into(), "datum".into()]) {
                Ok(_) => outcome("Claude Code", true, "datum taken out."),
                Err(why) => outcome("Claude Code", false, why),
            }
        });
    }
    if wanted(only, "agy") {
        out.push(if !(env.has)("agy") {
            outcome("Antigravity", false, "not found on this computer.")
        } else {
            // `agy mcp list` is a table: NAME TYPE STATUS COMMAND/URL.
            let listed = (env.run)("agy", &["mcp".into(), "list".into()]).unwrap_or_default();
            let same = listed.lines().any(|l| l.split_whitespace().next() == Some("datum") && l.trim_end().ends_with(exe.as_str()));
            let args: Vec<String> = if add { vec!["mcp".into(), "add".into(), "datum".into(), exe.clone()] } else { vec!["mcp".into(), "remove".into(), "datum".into()] };
            if add && same {
                outcome("Antigravity", false, "already set up.")
            } else {
                match (env.run)("agy", &args) {
                    Ok(_) => outcome("Antigravity", true, if add { "datum added (agy mcp add)." } else { "datum taken out." }),
                    Err(why) => outcome("Antigravity", false, why),
                }
            }
        });
    }
    let entry = |v: Value| if add { Some(v) } else { None };
    if wanted(only, "cursor") {
        let dir = env.home.join(".cursor");
        out.push(if dir.is_dir() { json_entry("Cursor", &dir.join("mcp.json"), "mcpServers", entry(json!({ "command": exe, "args": [] }))) } else { outcome("Cursor", false, "not found on this computer.") });
    }
    if wanted(only, "vscode") {
        let dir = env.config_dir.join("Code").join("User");
        out.push(if dir.is_dir() { json_entry("VS Code", &dir.join("mcp.json"), "servers", entry(json!({ "type": "stdio", "command": exe, "args": [] }))) } else { outcome("VS Code", false, "not found on this computer.") });
    }
    if wanted(only, "gemini") {
        out.push(if (env.has)("gemini") { json_entry("Gemini CLI", &env.home.join(".gemini").join("settings.json"), "mcpServers", entry(json!({ "command": exe, "args": [] }))) } else { outcome("Gemini CLI", false, "not found on this computer.") });
    }
    if wanted(only, "codex") {
        let dir = env.home.join(".codex");
        out.push(if dir.is_dir() || (env.has)("codex") { codex_entry(&dir.join("config.toml"), if add { Some(env.exe.as_path()) } else { None }) } else { outcome("Codex", false, "not found on this computer.") });
    }
    out
}

/// Register the server with every agent found (or those in `only`).
pub fn install(env: &Env, only: &[String]) -> Vec<Outcome> {
    work(env, only, true)
}

/// Take the server out of every agent (or those in `only`).
pub fn uninstall(env: &Env, only: &[String]) -> Vec<Outcome> {
    work(env, only, false)
}
