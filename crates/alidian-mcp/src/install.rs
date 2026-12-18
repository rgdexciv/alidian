//! `alidian-mcp install`: registers the server with every agent found on this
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
                // A .cmd or .bat (an npm shim) is run directly too: the standard
                // library quotes its arguments for cmd.exe, spaces in paths included.
                let out = std::process::Command::new(&path).args(args).output().map_err(|e| format!("{program} could not be run: {e}."))?;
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

/// A JSON document that keeps every object's keys in the order they were
/// written: a settings file is written back as it was, only our entry changed.
#[derive(Clone, Debug)]
enum Doc {
    Plain(Value),
    Array(Vec<Doc>),
    Object(Vec<(String, Doc)>),
}

impl Doc {
    fn to_value(&self) -> Value {
        match self {
            Doc::Plain(v) => v.clone(),
            Doc::Array(a) => Value::Array(a.iter().map(Doc::to_value).collect()),
            Doc::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), v.to_value())).collect()),
        }
    }

    fn from_value(v: &Value) -> Doc {
        match v {
            Value::Array(a) => Doc::Array(a.iter().map(Doc::from_value).collect()),
            Value::Object(o) => Doc::Object(o.iter().map(|(k, v)| (k.clone(), Doc::from_value(v))).collect()),
            other => Doc::Plain(other.clone()),
        }
    }
}

impl<'de> serde::Deserialize<'de> for Doc {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Doc, D::Error> {
        struct Visit;
        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = Doc;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("JSON")
            }
            fn visit_bool<E>(self, b: bool) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::Bool(b)))
            }
            fn visit_i64<E>(self, n: i64) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::from(n)))
            }
            fn visit_u64<E>(self, n: u64) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::from(n)))
            }
            fn visit_f64<E>(self, n: f64) -> Result<Doc, E> {
                Ok(Doc::Plain(serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)))
            }
            fn visit_str<E>(self, t: &str) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::String(t.to_string())))
            }
            fn visit_string<E>(self, t: String) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::String(t)))
            }
            fn visit_unit<E>(self) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::Null))
            }
            fn visit_none<E>(self) -> Result<Doc, E> {
                Ok(Doc::Plain(Value::Null))
            }
            fn visit_some<D2: serde::Deserializer<'de>>(self, d: D2) -> Result<Doc, D2::Error> {
                serde::Deserialize::deserialize(d)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut a: A) -> Result<Doc, A::Error> {
                let mut out = Vec::new();
                while let Some(x) = a.next_element()? {
                    out.push(x);
                }
                Ok(Doc::Array(out))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Doc, A::Error> {
                let mut out: Vec<(String, Doc)> = Vec::new();
                while let Some((k, v)) = m.next_entry::<String, Doc>()? {
                    // A key written twice: the last value, where the first stood.
                    match out.iter_mut().find(|(o, _)| *o == k) {
                        Some(slot) => slot.1 = v,
                        None => out.push((k, v)),
                    }
                }
                Ok(Doc::Object(out))
            }
        }
        d.deserialize_any(Visit)
    }
}

impl serde::Serialize for Doc {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::{SerializeMap, SerializeSeq};
        match self {
            Doc::Plain(v) => v.serialize(s),
            Doc::Array(a) => {
                let mut seq = s.serialize_seq(Some(a.len()))?;
                for x in a {
                    seq.serialize_element(x)?;
                }
                seq.end()
            }
            Doc::Object(o) => {
                let mut map = s.serialize_map(Some(o.len()))?;
                for (k, v) in o {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

/// Two program paths are the same (ignoring case on Windows).
fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}

fn backup_once(file: &Path) {
    let backup = PathBuf::from(format!("{}.alidian-backup", file.display()));
    if file.exists() && !backup.exists() {
        let _ = fs::copy(file, backup);
    }
}

/// Set (or with `None`, remove) `top.alidian` in a JSON config file.
fn json_entry(agent: &'static str, file: &Path, top: &str, entry: Option<Value>) -> Outcome {
    let mut doc = match fs::read_to_string(file) {
        Ok(text) if text.trim().is_empty() => Doc::Object(Vec::new()),
        Ok(text) => match serde_json::from_str::<Doc>(&text) {
            Ok(d @ Doc::Object(_)) => d,
            _ => return outcome(agent, false, format!("{} could not be read as JSON, so it was left alone: add alidian to it by hand.", file.display())),
        },
        Err(_) if entry.is_none() => return outcome(agent, false, "nothing to take out."),
        Err(_) => Doc::Object(Vec::new()),
    };
    let Doc::Object(fields) = &mut doc else {
        return outcome(agent, false, format!("{} could not be read as JSON, so it was left alone: add alidian to it by hand.", file.display()));
    };
    if !fields.iter().any(|(k, _)| k == top) {
        fields.push((top.to_string(), Doc::Object(Vec::new())));
    }
    let Some(Doc::Object(servers)) = fields.iter_mut().find(|(k, _)| k == top).map(|(_, v)| v) else {
        return outcome(agent, false, format!("{}'s \"{top}\" is not an object, so it was left alone.", file.display()));
    };
    let now = servers.iter().find(|(k, _)| k == "alidian").map(|(_, v)| v.to_value());
    if now == entry {
        return outcome(agent, false, if entry.is_some() { "already set up." } else { "nothing to take out." });
    }
    match &entry {
        Some(e) => match servers.iter_mut().find(|(k, _)| k == "alidian") {
            Some(slot) => slot.1 = Doc::from_value(e),
            None => servers.push(("alidian".into(), Doc::from_value(e))),
        },
        None => servers.retain(|(k, _)| k != "alidian"),
    }
    backup_once(file);
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    match fs::write(file, serde_json::to_string_pretty(&doc).unwrap_or_default() + "\n") {
        Ok(()) => outcome(agent, true, format!("{} {}.", if entry.is_some() { "alidian added to" } else { "alidian taken out of" }, file.display())),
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

/// Set (or remove) the `[mcp_servers.alidian]` section of Codex's config.
fn codex_entry(file: &Path, exe: Option<&Path>) -> Outcome {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return outcome("Codex", false, format!("{} could not be read ({e}), so it was left alone: add alidian to it by hand.", file.display())),
    };
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    if let Some(start) = lines.iter().position(|l| l.trim() == "[mcp_servers.alidian]") {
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
        lines.push("[mcp_servers.alidian]".into());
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
        Ok(()) => outcome("Codex", true, format!("{} {}.", if exe.is_some() { "alidian added to" } else { "alidian taken out of" }, file.display())),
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
            let add_it = |said: &str| match (env.run)("claude", &["mcp".into(), "add".into(), "--scope".into(), "user".into(), "alidian".into(), "--".into(), exe.clone()]) {
                Ok(_) => outcome("Claude Code", true, said.to_string()),
                Err(why) => outcome("Claude Code", false, format!("claude mcp add failed: {why}")),
            };
            match (env.run)("claude", &["mcp".into(), "get".into(), "alidian".into()]) {
                // Set up already: with this program, or with one elsewhere (moved, or an older copy).
                Ok(listed) => match listed.lines().find_map(|l| l.trim().strip_prefix("Command:")).map(str::trim) {
                    Some(command) if !same_path(command, &exe) => {
                        let _ = (env.run)("claude", &["mcp".into(), "remove".into(), "--scope".into(), "user".into(), "alidian".into()]);
                        add_it("alidian now starts this program (it started one elsewhere).")
                    }
                    _ => outcome("Claude Code", false, "already set up."),
                },
                Err(_) => add_it("alidian added (claude mcp add)."),
            }
        } else {
            match (env.run)("claude", &["mcp".into(), "remove".into(), "--scope".into(), "user".into(), "alidian".into()]) {
                Ok(_) => outcome("Claude Code", true, "alidian taken out."),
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
            let same = listed.lines().any(|l| l.split_whitespace().next() == Some("alidian") && l.trim_end().ends_with(exe.as_str()));
            let args: Vec<String> = if add { vec!["mcp".into(), "add".into(), "alidian".into(), exe.clone()] } else { vec!["mcp".into(), "remove".into(), "alidian".into()] };
            if add && same {
                outcome("Antigravity", false, "already set up.")
            } else {
                match (env.run)("agy", &args) {
                    Ok(_) => outcome("Antigravity", true, if add { "alidian added (agy mcp add)." } else { "alidian taken out." }),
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
