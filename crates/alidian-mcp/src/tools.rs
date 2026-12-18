//! The fourteen tools agents use. Each carries a call to the engine in the
//! Alidian tab (which decides it), or works on files in the allowed folders;
//! before anything that may change the project a checkpoint is kept.

use crate::checkpoint::Store;
use crate::config::Config;
use crate::hub::Link;
use crate::mcp::{Content, Ctx, ToolFuture, Tools};
use crate::paths::Folders;
use crate::wire::{Call, Cancel, Progress, Reply};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Text given back at most, in characters; longer is cut and said.
const MOST_TEXT: usize = 200_000;
/// Files one opening of a folder takes at most.
const MOST_FILES: usize = 10_000;
/// The largest arguments an agent may give one tool, as the engine holds them.
const MOST_ARGS: usize = 8 << 20;

const INSTRUCTIONS: &str = "Alidian is a point-cloud workbench open in the user's browser; these tools drive it.
A survey job goes: alidian_files (what is there) -> alidian_open (a cloud) -> alidian_wait (until it is read) -> alidian_run the Survey commands (analysis.run with {\"job\": {\"kind\": \"denoise\"}} then {\"kind\": \"classify\"}, analysis.dtm, analysis.contours with the DTM's result number) -> alidian_wait after each -> alidian_read the \"analysis\" topic for results -> alidian_save what the user needs (grids, drawings, the report).
alidian_recipe runs a whole pipeline in one call (\"Topo survey\", \"Clean and classify\", ...), on the open cloud or over a list of files.
alidian_query asks the cloud for numbers (heights, what a box holds, a section, classes); prefer it to judging pictures.
alidian_look gives a picture; with marks:true every drawn thing in view is numbered and listed.
alidian_commands finds a command and the arguments it takes; arguments are checked strictly.
What changes the project is undone with alidian_run edit.undo, or a checkpoint is put back with alidian_checkpoint.
Files are read and written only in the allowed folders (alidian_files lists them). Ask the user before deleting or replacing work.";

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({ "name": name, "description": description, "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false } })
}

fn list() -> Value {
    let place = json!({ "type": "object", "description": "{\"x\", \"y\"} in screen pixels, or {\"world\": [x, y, z]}." });
    json!([
        tool("alidian_status", "Whether an Alidian tab is connected, its version, the clouds open, what is running, the level agents have, and the folders agents may use.", json!({}), &[]),
        tool("alidian_commands", "Search Alidian's commands by words or group: each with its arguments (name, kind, required, meaning), an example, and whether it only views, edits or destroys.", json!({ "search": { "type": "string" }, "group": { "type": "string" }, "most": { "type": "integer", "minimum": 1, "maximum": 300 } }), &[]),
        tool("alidian_run", "Run one Alidian command with its arguments (see alidian_commands). Returns what it made and what Alidian said; a refusal comes back as an error in Alidian's words.", json!({ "id": { "type": "string" }, "args": { "type": "object" } }), &["id"]),
        tool("alidian_read", "Read one of Alidian's topics as JSON: scene, analysis, measure, draw, labels, clip, panels (with panel), work, agents, and the rest.", json!({ "topic": { "type": "string" }, "panel": { "type": "string" } }), &["topic"]),
        tool("alidian_files", "List a folder agents may use (the default folder when none is given): folders first, then files with their sizes.", json!({ "folder": { "type": "string" }, "most": { "type": "integer", "minimum": 1, "maximum": 5000 } }), &[]),
        tool("alidian_open", "Open a file or folder from the allowed folders in Alidian: a cloud (LAS, LAZ, E57, PLY, PCD, XYZ...), a recording folder (KITTI, nuScenes), a project (.alidian), labels, an orthophoto with its world file, control points. Then alidian_wait.", json!({ "path": { "type": "string" }, "paths": { "type": "array", "items": { "type": "string" } }, "as": { "type": "string", "enum": ["cloud", "project", "labels", "orthophoto", "controls", "folder", "packages"] }, "fresh": { "type": "boolean", "description": "Read a large cloud from its file again, not from the copy kept in the browser." } }), &[]),
        tool("alidian_save", "Save something from Alidian to a file in the allowed folders (never over a file already there): measurements, drawing (format geojson, dxf or obj), result (a table), grid (result, grid), labels, label-files (kind), project, clips, metrics, package (task), cloud (format las, laz, ply, pcd, xyz or e57), picture, report.", json!({ "what": { "type": "string" }, "path": { "type": "string" }, "format": { "type": "string" }, "result": { "type": "integer" }, "grid": { "type": "integer" }, "kind": { "type": "string" }, "task": { "type": "string" }, "scene": { "type": "integer" }, "scale": { "type": "integer", "minimum": 1, "maximum": 4 } }), &["what"]),
        tool("alidian_look", "A picture of the view (or of split view `view`), at most `width` pixels wide. With marks:true every drawn object, measurement and clip in view is numbered on it and listed; with grid:true a view from above carries world coordinates along its edges.", json!({ "view": { "type": "integer", "minimum": 0, "maximum": 3 }, "width": { "type": "integer", "minimum": 64, "maximum": 4096 }, "marks": { "type": "boolean" }, "grid": { "type": "boolean" } }), &[]),
        tool("alidian_pointer", "Click, double-click, drag, press, move or let go, at screen pixels or at a world place in view, as the user's mouse would.", json!({ "action": { "type": "string", "enum": ["click", "double", "drag", "down", "move", "up"] }, "at": place.clone(), "to": place, "button": { "type": "string", "enum": ["left", "right", "middle"] }, "mods": { "type": "array", "items": { "type": "string", "enum": ["ctrl", "alt", "shift", "meta"] } }, "view": { "type": "integer" } }), &["action", "at"]),
        tool("alidian_key", "Press a key chord in Alidian, as the user would: F, Ctrl+Z, Shift+Delete, Escape.", json!({ "chord": { "type": "string" } }), &["chord"]),
        tool("alidian_wait", "Wait until Alidian has finished reading files and running analyses and recipes (or `seconds` pass, 120 by default), with progress; then say what finished, failed, or is still running.", json!({ "seconds": { "type": "integer", "minimum": 1, "maximum": 1800 } }), &[]),
        tool("alidian_query", "Ask the open cloud for numbers, from every point of it: {\"query\": \"height\", \"at\": [x, y]}, {\"query\": \"region\", \"min\": [x, y], \"max\": [x, y]} or \"polygon\", {\"query\": \"section\", \"line\": [[x, y], ...]}, {\"query\": \"nearest\", \"to\": [x, y, z]}, {\"query\": \"classes\"}, {\"query\": \"sample\", ...}.", json!({ "ask": { "type": "object" }, "scene": { "type": "integer" } }), &["ask"]),
        tool("alidian_recipe", "Recipes, a pipeline in one call. action: list, show (name), run (name, values?, files?, save?: kinds to save for each file, such as measurements, drawing, grids, report), record, keep (name, about?), discard, cancel, save (recipe, or path of a recipe file), delete (name).", json!({ "action": { "type": "string", "enum": ["list", "show", "run", "record", "keep", "discard", "cancel", "save", "delete"] }, "name": { "type": "string" }, "about": { "type": "string" }, "values": { "type": "object" }, "files": { "type": "array", "items": { "type": "string" } }, "save": { "type": "array", "items": { "type": "string" } }, "recipe": { "type": "object" }, "path": { "type": "string" } }), &["action"]),
        tool("alidian_checkpoint", "Checkpoints of the project, kept before agents change it: action list, save (one now), or restore (id) to put one back (Full control).", json!({ "action": { "type": "string", "enum": ["list", "save", "restore"] }, "id": { "type": "string" } }), &["action"]),
    ])
}

fn prompts() -> Value {
    let file = json!({ "name": "file", "description": "The cloud's file, in the allowed folders.", "required": true });
    json!([
        { "name": "topo_survey", "description": "Clean, classify, a DTM and contours of a cloud, saved.", "arguments": [file.clone()] },
        { "name": "clean_and_classify", "description": "Remove noise and classify ground, vegetation and buildings.", "arguments": [file.clone()] },
        { "name": "volumes", "description": "A DTM, and volumes inside the selected outlines against a level.", "arguments": [file.clone(), { "name": "level", "description": "The level, in metres.", "required": true }] },
        { "name": "inspection", "description": "Floor flatness and deviation inside the selected outline.", "arguments": [file] },
    ])
}

fn prompt(name: &str, args: &Value) -> Result<Value, String> {
    let file = args.get("file").and_then(Value::as_str).unwrap_or("the cloud");
    let text = match name {
        "topo_survey" => format!("Open {file} in Alidian with alidian_open, wait, then run the recipe \"Topo survey\" with alidian_recipe. Check the results with alidian_read analysis and alidian_query, save the DTM grid, the contours as DXF and the report with alidian_save, and tell me what you made and where."),
        "clean_and_classify" => format!("Open {file} in Alidian, wait, run the recipe \"Clean and classify\", then tell me how many points each class holds (alidian_query classes)."),
        "volumes" => format!("Open {file} in Alidian, wait, check that the outlines to measure are selected (alidian_read draw), then run the recipe \"Volumes against a level\" with values {{\"level\": {}}}, and report cut, fill and net.", args.get("level").and_then(Value::as_str).unwrap_or("the level")),
        "inspection" => format!("Open {file} in Alidian, wait, check that the floor's outline is selected, run the recipe \"Inspection report\", and save the report."),
        _ => return Err(format!("There is no prompt \"{name}\".")),
    };
    Ok(json!({ "description": name, "messages": [{ "role": "user", "content": { "type": "text", "text": text } }] }))
}

fn cut(mut text: String) -> String {
    if text.chars().count() > MOST_TEXT {
        text = text.chars().take(MOST_TEXT).collect();
        text.push_str("\n[cut: the answer was longer; ask for less]");
    }
    text
}

fn pretty(v: &Value) -> String {
    cut(serde_json::to_string_pretty(v).unwrap_or_default())
}

/// A file name for a recipe: what a name can be written as.
fn recipe_file(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_alphanumeric() || " -_()".contains(c) { c } else { '_' }).collect();
    format!("{}.json", safe.trim())
}

pub struct AlidianTools {
    link: Link,
    config: Arc<Config>,
    folders: Folders,
    store: Store,
    /// The project's revision last seen, and the one the newest checkpoint holds.
    revs: Mutex<(Option<u64>, Option<u64>)>,
    /// The tab (its page load's id) the agent last worked with.
    tab: Mutex<Option<String>>,
}

impl AlidianTools {
    pub fn new(link: Link, config: Arc<Config>) -> AlidianTools {
        AlidianTools { folders: Folders::new(&config), store: Store::new(config.home.join("checkpoints")), link, config, revs: Mutex::new((None, None)), tab: Mutex::new(None) }
    }

    fn agent(ctx: &Ctx) -> String {
        if ctx.client.trim().is_empty() { "An agent".into() } else { ctx.client.clone() }
    }

    /// Carry a call to the engine; its refusal becomes the error.
    async fn engine_with(&self, ctx: &Ctx, tool: &str, args: Value, files: Vec<(PathBuf, u64)>) -> Result<(Value, Option<PathBuf>), String> {
        self.engine_rev(ctx, tool, args, files).await.map(|(v, f, _)| (v, f))
    }

    /// As engine_with, with the project's revision the reply came with.
    async fn engine_rev(&self, ctx: &Ctx, tool: &str, args: Value, files: Vec<(PathBuf, u64)>) -> Result<(Value, Option<PathBuf>, Option<u64>), String> {
        let call = Call { agent: Self::agent(ctx), who: ctx.session.to_string(), tool: tool.into(), args, files };
        let Reply { value, file } = self.link.call(call, ctx.progress.clone(), ctx.cancel.clone()).await?;
        let rev = value.get("rev").and_then(Value::as_u64);
        if let Some(rev) = rev {
            if let Ok(mut r) = self.revs.lock() {
                r.0 = Some(rev);
            }
        }
        if value.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok((value.get("value").cloned().unwrap_or(Value::Null), file, rev))
        } else {
            if let Some(f) = file {
                let _ = std::fs::remove_file(f);
            }
            Err(value.get("error").and_then(Value::as_str).unwrap_or("Alidian refused the call.").to_string())
        }
    }

    async fn engine(&self, ctx: &Ctx, tool: &str, args: Value) -> Result<Value, String> {
        self.engine_with(ctx, tool, args, Vec::new()).await.map(|(v, _)| v)
    }

    /// Keep a checkpoint when the project changed since the last one kept:
    /// the project as it is now (the user, a reload or another agent may
    /// have changed it), not as this program last saw it.
    async fn checkpoint_first(&self, ctx: &Ctx, note: &str) -> Result<(), String> {
        let quiet = Ctx { client: ctx.client.clone(), session: ctx.session, progress: Arc::new(|_, _| {}), cancel: ctx.cancel.clone() };
        let (_, _, now) = self.engine_rev(&quiet, "state", json!({}), Vec::new()).await?;
        let saved = self.revs.lock().map(|r| r.1).unwrap_or(None);
        if now.is_some() && now == saved {
            return Ok(());
        }
        self.checkpoint_now(ctx, note).await.map(|_| ())
    }

    async fn checkpoint_now(&self, ctx: &Ctx, note: &str) -> Result<Option<Value>, String> {
        let quiet = Ctx { client: ctx.client.clone(), session: ctx.session, progress: Arc::new(|_, _| {}), cancel: ctx.cancel.clone() };
        let (cp, back, rev) = self.engine_rev(&quiet, "checkpoint", json!({}), Vec::new()).await?;
        // A large project comes as bytes, in a file of this program's own.
        let project = match back {
            Some(file) => {
                let text = std::fs::read_to_string(&file).map_err(|e| format!("The checkpoint could not be read: {e}."));
                let _ = std::fs::remove_file(&file);
                text?
            }
            None => cp["project"].as_str().unwrap_or("").to_string(),
        };
        let made = self.store.save(note, &project, cp["clips"].as_str().unwrap_or("[]"))?;
        if let Ok(mut r) = self.revs.lock() {
            r.1 = rev;
        }
        Ok(made)
    }

    /// Hold the arguments to the tool's schema: no name it does not take, none it needs missing.
    fn check_args(name: &str, args: &Value) -> Result<(), String> {
        let tools = list();
        let schema = tools.as_array().and_then(|l| l.iter().find(|t| t["name"] == name)).map(|t| t["inputSchema"].clone()).ok_or_else(|| {
            let names: Vec<String> = list().as_array().map(|l| l.iter().filter_map(|t| t["name"].as_str().map(str::to_string)).collect()).unwrap_or_default();
            format!("There is no tool \"{name}\": the tools are {}.", names.join(", "))
        })?;
        let props = schema["properties"].as_object().cloned().unwrap_or_default();
        let given = match args {
            Value::Null => Map::new(),
            Value::Object(m) => m.clone(),
            _ => return Err(format!("{name}'s arguments are an object.")),
        };
        for key in given.keys() {
            if !props.contains_key(key) {
                let takes: Vec<&String> = props.keys().collect();
                return Err(format!("{name} takes no argument \"{key}\"; it takes: {}.", if takes.is_empty() { "nothing".to_string() } else { takes.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", ") }));
            }
        }
        for need in schema["required"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if given.get(need).is_none_or(Value::is_null) {
                return Err(format!("{name} needs \"{need}\"."));
            }
        }
        Ok(())
    }

    async fn status(&self, ctx: &Ctx) -> Result<Vec<Content>, String> {
        let folders: Vec<String> = self.folders.roots().iter().map(|r| self.folders.show(r)).collect();
        if self.link.page().is_none() {
            let how = format!("{} Files go in, and come from: {}.", crate::wire::NO_PAGE, folders.join(", "));
            return Ok(vec![Content::Text(pretty(&json!({ "connected": false, "how": how, "folders": folders })))]);
        }
        // Status always answers: a tab that refuses (agents switched off a
        // moment ago, or stopped) is said, not raised as an error.
        let mut state = match self.engine(ctx, "state", json!({})).await {
            Ok(state) => state,
            Err(why) => return Ok(vec![Content::Text(pretty(&json!({ "connected": true, "ready": false, "how": why, "folders": folders, "page": self.link.page() })))]),
        };
        if !state.is_object() {
            state = json!({ "state": state });
        }
        state["connected"] = json!(true);
        state["ready"] = json!(true);
        state["folders"] = json!(folders);
        state["page"] = json!(self.link.page());
        Ok(vec![Content::Text(pretty(&state))])
    }

    /// The files an opening hands over: (path, size, name in the folder,
    /// when it last changed in milliseconds since 1970, 0 when unknown).
    fn gather(&self, asked: &[String]) -> Result<Vec<(PathBuf, u64, String, u64)>, String> {
        let mut out = Vec::new();
        for a in asked {
            let path = self.folders.existing(a)?;
            if path.is_dir() {
                let base = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let mut stack = vec![(path.clone(), base)];
                while let Some((dir, rel)) = stack.pop() {
                    let mut entries: Vec<_> = std::fs::read_dir(&dir).map_err(|e| format!("{} could not be read: {e}.", dir.display()))?.flatten().collect();
                    entries.sort_by_key(|e| e.file_name());
                    for e in entries {
                        let Ok(kind) = e.file_type() else { continue };
                        let name = format!("{rel}/{}", e.file_name().to_string_lossy());
                        if kind.is_symlink() {
                            continue;
                        } else if kind.is_dir() {
                            stack.push((e.path(), name));
                        } else if kind.is_file() {
                            let meta = e.metadata().ok();
                            out.push((e.path(), meta.as_ref().map_or(0, |m| m.len()), name, meta.as_ref().map_or(0, changed_ms)));
                        }
                        if out.len() > MOST_FILES {
                            return Err(format!("{a} holds more than {MOST_FILES} files: open a smaller folder."));
                        }
                    }
                }
            } else {
                let meta = std::fs::metadata(&path).ok();
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                out.push((path, meta.as_ref().map_or(0, |m| m.len()), name, meta.as_ref().map_or(0, changed_ms)));
            }
        }
        if out.is_empty() {
            return Err("There is nothing to open there.".into());
        }
        Ok(out)
    }

    async fn open(&self, ctx: &Ctx, args: &Value) -> Result<String, String> {
        let mut asked: Vec<String> = args.get("paths").and_then(Value::as_array).map(|l| l.iter().filter_map(|p| p.as_str().map(str::to_string)).collect()).unwrap_or_default();
        if let Some(p) = args.get("path").and_then(Value::as_str) {
            asked.insert(0, p.to_string());
        }
        if asked.is_empty() {
            return Err("alidian_open needs a \"path\" (or \"paths\").".into());
        }
        let files = self.gather(&asked)?;
        self.checkpoint_first(ctx, "before opening").await?;
        let listed: Vec<Value> = files.iter().map(|(_, size, name, modified)| json!({ "name": name, "size": size, "modified": modified })).collect();
        let mut engine_args = json!({ "files": listed });
        if let Some(kind) = args.get("as") {
            engine_args["as"] = kind.clone();
        }
        if let Some(fresh) = args.get("fresh") {
            engine_args["fresh"] = fresh.clone();
        }
        let sends = files.iter().map(|(p, size, _, _)| (p.clone(), *size)).collect();
        let (plan, _) = self.engine_with(ctx, "open", engine_args, sends).await?;
        Ok(format!("Opening {} file{} as {}. Call alidian_wait until it is read.", files.len(), if files.len() == 1 { "" } else { "s" }, plan.get("as").and_then(Value::as_str).unwrap_or("a cloud")))
    }

    /// Write what was saved to a new file in the allowed folders.
    async fn save(&self, ctx: &Ctx, args: &Value) -> Result<String, String> {
        let asked = args.get("path").and_then(Value::as_str).unwrap_or("").to_string();
        // Refuse a bad place before Alidian makes anything.
        if !asked.is_empty() {
            self.folders.check(&asked)?;
        }
        let mut engine_args = args.clone();
        if let Some(m) = engine_args.as_object_mut() {
            m.remove("path");
        }
        let (made, back) = self.engine_with(ctx, "save", engine_args, Vec::new()).await?;
        let written = if let Some(file) = made.get("file") {
            let name = file["name"].as_str().unwrap_or("alidian-file");
            let target = self.folders.new_file(&asked, name)?;
            let bytes = if let Some(text) = file["text"].as_str() {
                text.as_bytes().to_vec()
            } else {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD.decode(file["base64"].as_str().unwrap_or("")).map_err(|_| "Alidian's file could not be read.".to_string())?
            };
            write_new(&target, &bytes)?;
            (target, bytes.len() as u64)
        } else {
            let name = made.get("name").and_then(Value::as_str).unwrap_or("alidian-file");
            let from = back.ok_or("The Alidian tab sent no bytes back.")?;
            // A name taken since it was chosen is never written over: the next is tried.
            let mut placed = Err(format!("No free name for {name} could be found."));
            for _ in 0..5 {
                let target = match self.folders.new_file(&asked, name) {
                    Ok(t) => t,
                    Err(why) => {
                        placed = Err(why);
                        break;
                    }
                };
                match crate::paths::move_new(&from, &target) {
                    Ok(size) => {
                        placed = Ok((target, size));
                        break;
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => {
                        placed = Err(format!("{} could not be written: {e}.", target.display()));
                        break;
                    }
                }
            }
            // Whatever happened, the bytes the page sent are not left behind.
            let _ = std::fs::remove_file(&from);
            placed?
        };
        Ok(format!("Saved {} ({} bytes).", self.folders.show(&written.0), written.1))
    }

    async fn look(&self, ctx: &Ctx, args: &Value) -> Result<Vec<Content>, String> {
        let (seen, back) = self.engine_with(ctx, "look", args.clone(), Vec::new()).await?;
        let from = back.ok_or("The Alidian tab sent no picture back.")?;
        let png = crate::paths::read_small(&from, MOST_PICTURE);
        let _ = std::fs::remove_file(&from);
        let png = png?;
        let mut lines = Vec::new();
        for m in seen.get("marks").and_then(Value::as_array).into_iter().flatten() {
            let label = m["label"].as_str().map(|l| format!(" ({l})")).unwrap_or_default();
            let at = m["at"].as_array().map(|a| format!("{:.2}, {:.2}", a.first().and_then(Value::as_f64).unwrap_or(0.0), a.get(1).and_then(Value::as_f64).unwrap_or(0.0))).unwrap_or_default();
            lines.push(format!("{}: {} {}{label} at {at} of the picture; world {}; id {}", m["n"], m["what"].as_str().unwrap_or(""), m["name"].as_str().unwrap_or(""), m["world"], m["id"]));
        }
        let ticks = seen.get("ticks").and_then(Value::as_array).map_or(0, Vec::len);
        let mut text = if lines.is_empty() { "No marks.".to_string() } else { format!("Marks:\n{}", lines.join("\n")) };
        if ticks > 0 {
            text.push_str(&format!("\nEdge coordinates: {}", seen["ticks"]));
        }
        Ok(vec![Content::Image { png }, Content::Text(cut(text))])
    }

    /// Poll Alidian until nothing runs, or the time is up.
    async fn wait(&self, ctx: &Ctx, seconds: u64, for_recipe: bool) -> Result<Value, String> {
        let until = Instant::now() + Duration::from_secs(seconds);
        let quiet = Ctx { client: ctx.client.clone(), session: ctx.session, progress: Arc::new(|_, _| {}), cancel: ctx.cancel.clone() };
        loop {
            let state = self.engine(&quiet, "state", json!({})).await?;
            if state["stopped"] == true {
                return Err("Stopped by the user in the Agents panel: nothing more is done until they press Resume.".into());
            }
            let mut parts: Vec<String> = Vec::new();
            let mut fractions: Vec<f64> = Vec::new();
            for a in state["analyses"].as_array().into_iter().flatten() {
                let p = a["progress"].as_f64().unwrap_or(0.0);
                fractions.push(p);
                parts.push(format!("{} {:.0}%", a["title"].as_str().unwrap_or("An analysis"), p * 100.0));
            }
            for j in state["jobs"].as_array().into_iter().flatten().filter(|j| j["state"] == "reading") {
                let p = j["progress"].as_f64().unwrap_or(0.0);
                fractions.push(p);
                parts.push(format!("reading {} {:.0}%", j["name"].as_str().unwrap_or("a file"), p * 100.0));
            }
            let recipe = &state["recipe"];
            let recipe_running = recipe.is_object() && recipe["done"] == false;
            if recipe_running {
                parts.push(format!("recipe {}: step {} of {}", recipe["name"].as_str().unwrap_or(""), recipe["step"], recipe["of"]));
            }
            let busy = state["busy"] == true || recipe_running;
            if !busy && (!for_recipe || !recipe_running) {
                return Ok(state);
            }
            let fraction = if fractions.is_empty() { 0.0 } else { fractions.iter().sum::<f64>() / fractions.len() as f64 };
            (ctx.progress)(fraction, &parts.join(", "));
            if Instant::now() >= until {
                return Err(format!("After {seconds} s, still running: {}. Call alidian_wait again to keep waiting.", parts.join(", ")));
            }
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(500)) => {}
                () = ctx.cancel.cancelled() => return Err(crate::wire::CANCELLED.into()),
            }
        }
    }

    async fn query(&self, ctx: &Ctx, args: &Value) -> Result<String, String> {
        let mut run_args = json!({ "ask": args.get("ask").cloned().unwrap_or(Value::Null) });
        if let Some(scene) = args.get("scene") {
            run_args["scene"] = scene.clone();
        }
        let asked = self.engine(ctx, "run", json!({ "id": "query.ask", "args": run_args })).await?;
        let n = asked["value"]["query"].as_u64().ok_or("Alidian gave the query no number.")?;
        let until = Instant::now() + Duration::from_secs(600);
        loop {
            let state = self.engine(ctx, "answer", json!({ "query": n })).await?;
            if state["done"] == true {
                return match state.get("error").and_then(Value::as_str) {
                    Some(why) => Err(why.to_string()),
                    None => Ok(pretty(&state["answer"])),
                };
            }
            (ctx.progress)(state["progress"].as_f64().unwrap_or(0.0), "Asking the cloud");
            if Instant::now() >= until {
                return Err("The query took more than ten minutes.".into());
            }
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(300)) => {}
                () = ctx.cancel.cancelled() => return Err(crate::wire::CANCELLED.into()),
            }
        }
    }

    /// Recipes the user kept, written as files so they travel.
    fn mirror(&self, recipes: &Value) {
        let dir = self.config.home.join("recipes");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        for r in recipes.as_array().into_iter().flatten().filter(|r| r["builtin"] == false) {
            let Some(name) = r["name"].as_str() else { continue };
            let kept = json!({ "name": name, "about": r["about"], "note": r["note"], "steps": r["steps"] });
            let _ = std::fs::write(dir.join(recipe_file(name)), serde_json::to_string_pretty(&kept).unwrap_or_default());
        }
    }

    async fn run_command(&self, ctx: &Ctx, id: &str, args: Value) -> Result<Value, String> {
        self.engine(ctx, "run", json!({ "id": id, "args": args })).await
    }

    async fn recipe(&self, ctx: &Ctx, args: &Value) -> Result<String, String> {
        let action = args.get("action").and_then(Value::as_str).unwrap_or("");
        let name = args.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        match action {
            "list" | "show" => {
                let listed = self.engine(ctx, "recipes", json!({})).await?;
                self.mirror(&listed["recipes"]);
                if action == "show" {
                    let found = listed["recipes"].as_array().and_then(|l| l.iter().find(|r| r["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(&name)))).cloned();
                    return found.map(|r| pretty(&r)).ok_or_else(|| format!("There is no recipe \"{name}\"."));
                }
                Ok(pretty(&listed))
            }
            "record" => self.run_command(ctx, "recipe.record", Value::Null).await.map(|_| "Recording: what is changed from now is kept as the recipe's steps. Use action keep with a name to keep it.".into()),
            "discard" => self.run_command(ctx, "recipe.record_cancel", Value::Null).await.map(|_| "Recording stopped; nothing kept.".into()),
            "cancel" => self.run_command(ctx, "recipe.cancel", Value::Null).await.map(|_| "The recipe was cancelled.".into()),
            "keep" => {
                self.run_command(ctx, "recipe.record_stop", json!({ "name": name, "about": args.get("about").cloned().unwrap_or(json!("")) })).await?;
                let listed = self.engine(ctx, "recipes", json!({})).await?;
                self.mirror(&listed["recipes"]);
                Ok(format!("Recipe {name} kept."))
            }
            "save" => {
                let recipe = match (args.get("recipe"), args.get("path").and_then(Value::as_str)) {
                    (Some(r), _) => r.clone(),
                    (None, Some(path)) => {
                        let file = self.folders.existing(path)?;
                        let bytes = crate::paths::read_small(&file, MOST_RECIPE_FILE)?;
                        serde_json::from_slice(&bytes).map_err(|e| format!("{path} is not a recipe: {e}."))?
                    }
                    _ => return Err("Saving a recipe needs the \"recipe\", or the \"path\" of a recipe file.".into()),
                };
                self.run_command(ctx, "recipe.save", json!({ "recipe": recipe })).await?;
                Ok(format!("Recipe {} kept.", recipe["name"].as_str().unwrap_or("")))
            }
            "delete" => {
                self.run_command(ctx, "recipe.delete", json!({ "name": name })).await?;
                let _ = std::fs::remove_file(self.config.home.join("recipes").join(recipe_file(&name)));
                Ok(format!("Recipe {name} deleted."))
            }
            "run" => {
                let files: Vec<String> = args.get("files").and_then(Value::as_array).map(|l| l.iter().filter_map(|f| f.as_str().map(str::to_string)).collect()).unwrap_or_default();
                if files.is_empty() {
                    return self.recipe_once(ctx, &name, args.get("values"), None).await;
                }
                let kinds: Vec<String> = args.get("save").and_then(Value::as_array).map(|l| l.iter().filter_map(|f| f.as_str().map(str::to_string)).collect()).unwrap_or_default();
                let mut report = Vec::new();
                for (i, f) in files.iter().enumerate() {
                    (ctx.progress)(i as f64 / files.len() as f64, &format!("{name} on {f}"));
                    let outcome = self.recipe_on_file(ctx, &name, args.get("values"), f, &kinds).await;
                    report.push(match outcome {
                        Ok(said) => format!("{f}: {said}"),
                        Err(why) => format!("{f}: failed: {why}"),
                    });
                    if ctx.cancel.is_cancelled() {
                        break;
                    }
                }
                Ok(report.join("\n"))
            }
            _ => Err("The recipe actions are list, show, run, record, keep, discard, cancel, save and delete.".into()),
        }
    }

    /// Run a recipe and wait for its end.
    async fn recipe_once(&self, ctx: &Ctx, name: &str, values: Option<&Value>, scene: Option<u64>) -> Result<String, String> {
        self.checkpoint_first(ctx, &format!("before the recipe {name}")).await?;
        let mut run_args = json!({ "name": name });
        if let Some(v) = values {
            run_args["values"] = v.clone();
        }
        if let Some(s) = scene {
            run_args["scene"] = json!(s);
        }
        self.run_command(ctx, "recipe.run", run_args).await?;
        let state = self.wait(ctx, 1800, true).await?;
        let done = &state["recipe"];
        match done.get("failed_at").and_then(Value::as_u64) {
            Some(step) => Err(format!("{name} stopped at step {step}: {}", done["why"].as_str().unwrap_or(""))),
            None if done["cancelled"] == true => Err(format!("{name} was cancelled.")),
            None => Ok(format!("{name} done.")),
        }
    }

    /// Open a file, run a recipe on it, save what was asked into out/<file>/, close it.
    async fn recipe_on_file(&self, ctx: &Ctx, name: &str, values: Option<&Value>, file: &str, kinds: &[String]) -> Result<String, String> {
        self.open(ctx, &json!({ "path": file, "as": "cloud" })).await?;
        let file_name = Path::new(file).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let stem = file_name.rsplit_once('.').map_or(file_name.clone(), |(s, _)| s.to_string());
        let state = self.wait(ctx, 1800, false).await?;
        let scene = state["clouds"].as_array().and_then(|l| l.iter().rev().find(|c| c["name"] == file_name.as_str())).and_then(|c| c["id"].as_u64()).ok_or_else(|| format!("{file_name} did not open."))?;
        let ran = self.recipe_once(ctx, name, values, Some(scene)).await;
        let mut saved = Vec::new();
        let mut failed = Vec::new();
        // A folder of the file's own, named with a slash so "site.2024" is a folder.
        let folder = format!("out/{stem}/");
        if ran.is_ok() {
            for kind in kinds {
                let (what, format) = kind.split_once(':').map_or((kind.as_str(), None), |(w, f)| (w, Some(f)));
                if what == "grids" {
                    match self.engine(ctx, "read", json!({ "topic": "analysis" })).await {
                        Ok(analysis) => {
                            for r in analysis["results"].as_array().into_iter().flatten().filter(|r| r["cloud"] == file_name.as_str()) {
                                for (k, g) in r["grids"].as_array().into_iter().flatten().enumerate() {
                                    if g["held"] == true {
                                        match self.save(ctx, &json!({ "what": "grid", "result": r["id"], "grid": k, "path": folder })).await {
                                            Ok(s) => saved.push(s),
                                            Err(why) => failed.push(format!("grid {k}: {why}")),
                                        }
                                    }
                                }
                            }
                        }
                        Err(why) => failed.push(format!("grids: {why}")),
                    }
                    continue;
                }
                let mut save_args = json!({ "what": what, "path": folder });
                if let Some(f) = format {
                    save_args["format"] = json!(f);
                }
                if what == "cloud" {
                    save_args["scene"] = json!(scene);
                }
                match self.save(ctx, &save_args).await {
                    Ok(s) => saved.push(s),
                    Err(why) => failed.push(format!("{kind}: {why}")),
                }
            }
        }
        // Closed whatever happened before; a close the tab refuses is said.
        let left = match self.run_command(ctx, "scene.close", json!({ "id": scene })).await {
            Ok(_) => String::new(),
            Err(why) => format!(" {file_name} was left open: {why}"),
        };
        match ran {
            Ok(said) => {
                let mut parts = vec![said];
                parts.extend(saved);
                if !failed.is_empty() {
                    parts.push(format!("Saving failed for {}.", failed.join("; ")));
                }
                Ok(format!("{}{left}", parts.join(" ")))
            }
            Err(why) => Err(format!("{why}{left}")),
        }
    }

    async fn checkpoint(&self, ctx: &Ctx, args: &Value) -> Result<String, String> {
        match args.get("action").and_then(Value::as_str).unwrap_or("") {
            "list" => Ok(pretty(&json!({ "checkpoints": self.store.list(), "folder": self.config.home.join("checkpoints").display().to_string() }))),
            "save" => Ok(match self.checkpoint_now(ctx, "saved by an agent").await? {
                Some(made) => format!("Checkpoint {} kept.", made["id"].as_str().unwrap_or("")),
                None => "The project is as the newest checkpoint holds it: nothing new kept.".into(),
            }),
            "restore" => {
                let id = args.get("id").and_then(Value::as_str).ok_or("Restoring needs the checkpoint's \"id\".")?;
                let (project, clips) = self.store.read(id)?;
                self.checkpoint_first(ctx, "before restoring a checkpoint").await?;
                let back = self.engine(ctx, "restore", json!({ "project": project, "clips": clips })).await?;
                Ok(format!("Checkpoint {id} restored. {}", back["note"].as_str().unwrap_or("")))
            }
            _ => Err("The checkpoint actions are list, save and restore.".into()),
        }
    }

    /// Whether a different tab took over since the agent's last call; the
    /// tab now connected becomes the one it works with.
    fn tab_changed(&self) -> bool {
        let now = self.link.page().map(|p| p.tab).filter(|t| !t.is_empty());
        let Ok(mut seen) = self.tab.lock() else { return false };
        let changed = matches!((&*seen, &now), (Some(a), Some(b)) if a != b);
        if now.is_some() {
            *seen = now;
        }
        changed
    }

    async fn dispatch(&self, name: &str, args: Value, ctx: Ctx) -> Result<Vec<Content>, String> {
        // Too large is refused before anything is copied or sent.
        if serde_json::to_vec(&args).map_or(true, |v| v.len() > MOST_ARGS) {
            return Err(format!("The arguments are too large: at most {} MB.", MOST_ARGS >> 20));
        }
        Self::check_args(name, &args)?;
        // Another tab took over: said first, so no call lands on a project
        // the agent has not seen; alidian_status says it and answers.
        let took_over = self.tab_changed();
        if took_over && name != "alidian_status" {
            return Err(crate::wire::TAB_CHANGED.into());
        }
        let text = |s: String| Ok(vec![Content::Text(s)]);
        match name {
            "alidian_status" if took_over => {
                let mut said = self.status(&ctx).await?;
                said.insert(0, Content::Text("A different Alidian tab is connected now: its project may not be the one you were working on.".into()));
                Ok(said)
            }
            "alidian_status" => self.status(&ctx).await,
            "alidian_commands" => text(pretty(&self.engine(&ctx, "commands", args).await?)),
            "alidian_run" => {
                self.checkpoint_first(&ctx, "before alidian_run").await?;
                let id = args["id"].as_str().unwrap_or("").to_string();
                let done = self.run_command(&ctx, &id, args.get("args").cloned().unwrap_or(Value::Null)).await?;
                let said = done["said"].as_str().unwrap_or("");
                text(if done["value"].is_null() { if said.is_empty() { "Done.".into() } else { said.to_string() } } else { pretty(&json!({ "value": done["value"], "said": said })) })
            }
            "alidian_read" => text(pretty(&self.engine(&ctx, "read", args).await?)),
            "alidian_files" => {
                let most = args.get("most").and_then(Value::as_u64).unwrap_or(500).clamp(1, 5000) as usize;
                text(pretty(&self.folders.list(args.get("folder").and_then(Value::as_str), most)?))
            }
            "alidian_open" => text(self.open(&ctx, &args).await?),
            "alidian_save" => text(self.save(&ctx, &args).await?),
            "alidian_look" => self.look(&ctx, &args).await,
            "alidian_pointer" => {
                self.checkpoint_first(&ctx, "before alidian_pointer").await?;
                text(pretty(&self.engine(&ctx, "pointer", args).await?))
            }
            "alidian_key" => {
                self.checkpoint_first(&ctx, "before alidian_key").await?;
                text(pretty(&self.engine(&ctx, "key", args).await?))
            }
            "alidian_wait" => {
                let seconds = args.get("seconds").and_then(Value::as_u64).unwrap_or(120).clamp(1, 1800);
                let state = self.wait(&ctx, seconds, false).await?;
                text(format!("Nothing is running. {}", state["message"].as_str().unwrap_or("")))
            }
            "alidian_query" => text(self.query(&ctx, &args).await?),
            "alidian_recipe" => text(self.recipe(&ctx, &args).await?),
            "alidian_checkpoint" => text(self.checkpoint(&ctx, &args).await?),
            _ => Err(format!("There is no tool \"{name}\".")),
        }
    }
}

/// The largest recipe file read (a recipe is a few kilobytes; a path naming
/// a scan is refused unread).
const MOST_RECIPE_FILE: u64 = 1 << 20;
/// The largest picture of the view taken back from the tab.
const MOST_PICTURE: u64 = 256 << 20;

/// When a file last changed, in milliseconds since 1970 (0 when unknown).
fn changed_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Write a new file, failing rather than replacing one that appeared meanwhile.
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("{} could not be written: {e}.", path.display()))?;
    file.write_all(bytes).map_err(|e| format!("{} could not be written: {e}.", path.display()))
}

impl Tools for AlidianTools {
    fn list(&self) -> Value {
        list()
    }

    fn instructions(&self) -> String {
        INSTRUCTIONS.to_string()
    }

    fn prompts(&self) -> Value {
        prompts()
    }

    fn prompt(&self, name: &str, args: &Value) -> Result<Value, String> {
        prompt(name, args)
    }

    fn client_named(&self, name: &str) {
        self.link.set_name(name);
    }

    fn call<'a>(&'a self, name: &'a str, args: Value, ctx: Ctx) -> ToolFuture<'a> {
        Box::pin(self.dispatch(name, args, ctx))
    }
}

/// For tests and the program: a progress that does nothing, a cancel never set.
pub fn plain_ctx(client: &str) -> Ctx {
    let progress: Progress = Arc::new(|_, _| {});
    Ctx { client: client.into(), session: 0, progress, cancel: Cancel::new() }
}
