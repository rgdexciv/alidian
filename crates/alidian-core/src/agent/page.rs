//! What agents look at, save, open and take back. The engine decides each:
//! what is marked on a picture and where, the world coordinates along its
//! edges, what a saved file holds and its name, what kind of opening a set of
//! files is and whether the level allows it, what a checkpoint holds and what
//! a restore keeps. The page carries out the few things only it can (the
//! picture, a cloud export in the worker, handing bytes to the importer) and
//! finishes their steps with `agent_done`.

use super::Level;
use crate::command_docs::Effect;
use crate::draw::Shape as Drawn;
use crate::session::Session;
use serde_json::{json, Value};

/// Marks on one picture at most.
pub const MOST_MARKS: usize = 200;
/// Files one opening may hand over.
pub const MOST_FILES: usize = 10_000;

/// Bytes as base64, the standard alphabet with padding.
/// Said when the page could not read or picture the view.
const VIEW_UNREAD: &str = "The view could not be read.";

pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(char::from(ABC[((n >> (18 - 6 * k)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A step a round number of units long, near `span` / 6: 1, 2 or 5 times a power of ten.
fn nice_step(span: f64) -> f64 {
    let rough = (span / 6.0).max(1e-9);
    let ten = 10f64.powf(rough.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * ten).find(|s| *s >= rough).unwrap_or(10.0 * ten)
}

fn tick_text(value: f64, step: f64) -> String {
    let decimals = if step >= 1.0 { 0 } else { (-step.log10().floor()) as usize };
    format!("{value:.decimals$}")
}

impl Session {
    fn level_allows(&self, effect: Effect, what: &str) -> Result<(), String> {
        let level = self.agents.settings.level;
        if level.allows(effect) {
            return Ok(());
        }
        let needs = if effect == Effect::Destroy { Level::Full } else { Level::Work };
        Err(format!("{what}, which {} does not allow. The user can give agents {} in the Agents panel.", level.title(), needs.title()))
    }

    /// The things in view `view` an agent may point at, numbered, with where
    /// each is seen as fractions of the view's picture.
    fn marks(&self, view: usize) -> Vec<Value> {
        let Some(port) = self.viewports().get(view) else {
            return Vec::new();
        };
        let camera = if view == 0 { &self.camera } else { &port.camera };
        let aspect = port.rect[2] / port.rect[3].max(1.0);
        let seen = |world: [f64; 3]| camera.project(self.to_local(world), aspect).filter(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v));
        let mut out: Vec<Value> = Vec::new();
        let mut push = |what: &str, id: Value, name: &str, label: Value, world: [f64; 3]| {
            if out.len() < MOST_MARKS {
                if let Some((u, v)) = seen(world) {
                    out.push(json!({ "n": out.len() + 1, "what": what, "id": id, "name": name, "label": label, "world": world, "at": [u, v] }));
                }
            }
        };
        for o in self.drawing.objects.iter().filter(|o| self.shown(o)) {
            let (what, place) = match &o.shape {
                Drawn::Cuboid { center, .. } => ("box", *center),
                Drawn::Polyline { points } | Drawn::Polygon { points } => {
                    let n = points.len().max(1) as f64;
                    let mean = [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / n);
                    (if matches!(o.shape, Drawn::Polygon { .. }) { "polygon" } else { "line" }, mean)
                }
            };
            push(what, json!(o.id.0), &o.name, json!(o.label), place);
        }
        for m in &self.measures {
            if let Some(place) = m.anchor() {
                push(m.kind.id(), json!(m.id), &m.name, Value::Null, place);
            }
        }
        let (lo, hi) = self.world_bounds();
        for c in &self.clips {
            let place = match &c.shape {
                crate::clip::Shape::Box { center, .. } => Some(*center),
                crate::clip::Shape::Slab { point, .. } => Some(*point),
                crate::clip::Shape::Polygon { ring, .. } => {
                    let n = ring.len().max(1) as f64;
                    Some([ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n, (lo[2] + hi[2]) / 2.0])
                }
                crate::clip::Shape::Height { .. } => None,
            };
            if let Some(place) = place {
                push("clip", json!(c.id), &c.name, Value::Null, place);
            }
        }
        out
    }

    /// World coordinates along the bottom and left edges of a view seen from
    /// straight above, flat, east to the right; none otherwise.
    fn ticks(&self, view: usize) -> Vec<Value> {
        let Some(port) = self.viewports().get(view) else {
            return Vec::new();
        };
        let camera = if view == 0 { &self.camera } else { &port.camera };
        let level = camera.forward().dot(glam::Vec3::NEG_Z) > 0.999 && camera.right().x > 0.999;
        if !(camera.ortho && level) {
            return Vec::new();
        }
        let aspect = port.rect[2] / port.rect[3].max(1.0);
        let o = self.origin();
        let at = |u: f32, v: f32| {
            let p = camera.ray(u, v, aspect).0;
            [f64::from(p.x) + o[0], f64::from(p.y) + o[1]]
        };
        let mut out = Vec::new();
        let (left, right) = (at(0.0, 1.0)[0], at(1.0, 1.0)[0]);
        let (top, bottom) = (at(0.0, 0.0)[1], at(0.0, 1.0)[1]);
        for (edge, a, b) in [("bottom", left, right), ("left", top, bottom)] {
            if !(a.is_finite() && b.is_finite()) || (b - a).abs() < 1e-9 {
                continue;
            }
            let step = nice_step((b - a).abs());
            let (lo, hi) = (a.min(b), a.max(b));
            let mut x = (lo / step).ceil() * step;
            while x <= hi && out.len() < 64 {
                out.push(json!({ "edge": edge, "at": (x - a) / (b - a), "text": tick_text(x, step) }));
                x += step;
            }
        }
        out
    }

    pub(crate) fn agent_look(&mut self, args: &Value, agent: &str) -> (Result<Value, String>, String) {
        // The view settles where it is going: what the agent sees is what it later clicks on.
        self.show_look();
        let view = args.get("view").and_then(Value::as_u64).unwrap_or(0) as usize;
        let what = format!("look at view {view}");
        if self.viewports().get(view).is_none() {
            return (Err(format!("There is no view {view}: the views are 0 to {}.", self.viewports().len().saturating_sub(1))), what);
        }
        let width = args.get("width").and_then(Value::as_u64).unwrap_or(1600).clamp(64, 4096);
        let marks = if args.get("marks").and_then(Value::as_bool) == Some(true) { self.marks(view) } else { Vec::new() };
        let ticks = if args.get("grid").and_then(Value::as_bool) == Some(true) { self.ticks(view) } else { Vec::new() };
        let step = self.agent_step(agent, "look", &what);
        self.step_says(step, format!("Looked at view {view}."));
        let rect = self.viewports().get(view).map(|p| p.rect);
        (Ok(json!({ "page": "look", "step": step, "view": view, "rect": rect, "width": width, "marks": marks, "ticks": ticks, "fail": VIEW_UNREAD })), what)
    }

    pub(crate) fn agent_save(&mut self, args: &Value, agent: &str) -> (Result<Value, String>, String) {
        let kind = args.get("what").and_then(Value::as_str).unwrap_or("").to_string();
        let what = format!("save {kind}");
        let made = |name: String, text: String| Ok(json!({ "file": { "name": name, "text": text } }));
        let num = |k: &str| args.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        let objects = || self.drawing.objects.iter().cloned().collect::<Vec<_>>();
        let file: Result<Value, String> = match kind.as_str() {
            "measurements" => made("alidian-measurements.csv".into(), self.measures_csv()),
            "drawing" => match args.get("format").and_then(Value::as_str).unwrap_or("geojson") {
                "geojson" => made("alidian-drawing.geojson".into(), crate::draw::export::geojson_in(&objects(), self.crs.system)),
                "dxf" => made("alidian-drawing.dxf".into(), crate::draw::export::dxf_in(&objects(), self.crs.system)),
                "obj" => made("alidian-drawing.obj".into(), crate::draw::export::obj(&objects())),
                _ => Err("A drawing is saved as geojson, dxf or obj.".into()),
            },
            "result" => match num("result") {
                Some(id) => self.result_csv(id).ok_or_else(|| format!("Result {id} has no table to save.")).and_then(|csv| made(format!("alidian-result-{id}.csv"), csv)),
                None => Err("This needs the \"result\" number.".into()),
            },
            "grid" => match num("result") {
                Some(id) => {
                    let k = num("grid").unwrap_or(0);
                    self.result_grid_ascii(id, k as usize).ok_or_else(|| format!("Result {id} has no grid {k} held to save.")).and_then(|asc| made(format!("alidian-grid-{id}-{}.asc", k + 1), asc))
                }
                None => Err("This needs the \"result\" number.".into()),
            },
            "labels" => made("alidian-labels.json".into(), self.label_list().taxonomy.to_json()),
            "label-files" => {
                let kind = args.get("kind").and_then(Value::as_str).unwrap_or("kitti").to_string();
                self.label_files(&kind).and_then(|(files, message)| {
                    let when = self.dos_now();
                    let zip = crate::zip::store(&files, when)?;
                    self.say(&message);
                    Ok(json!({ "file": { "name": format!("alidian-{}-labels.zip", kind.replace('_', "-")), "base64": base64(&zip) } }))
                })
            }
            "project" => made("alidian-project.alidian".into(), self.project_json()),
            "clips" => made("alidian-clips.json".into(), self.clips_json()),
            "metrics" => made("alidian-metrics.csv".into(), self.metrics_csv()),
            "package" => match args.get("task").and_then(Value::as_str) {
                // Sending a task changes it: Work at least.
                Some(task) => self.level_allows(Effect::Edit, "Sending a task changes it").and_then(|()| self.package_json(task)).and_then(|text| made(format!("alidian-task-{task}.alidian"), text)),
                None => Err("This needs the \"task\" to send.".into()),
            },
            "cloud" => {
                let format = args.get("format").and_then(Value::as_str).unwrap_or("las").to_string();
                let scene = match args.get("scene").and_then(Value::as_u64) {
                    Some(n) => u32::try_from(n).ok().filter(|s| self.scene(*s).is_some()).ok_or_else(|| "There is no such cloud.".to_string()),
                    None => self.scenes().next().map(|(id, _)| id).ok_or_else(|| "Open a cloud first.".to_string()),
                };
                match (crate::export::format_named(&format), scene) {
                    (None, _) => Err("A cloud is saved as las, laz, ply, pcd, xyz or e57.".into()),
                    (_, Err(why)) => Err(why),
                    (Some(_), Ok(scene)) => {
                        let base = self.scene(scene).map(|s| s.name.rsplit_once('.').map_or(s.name.clone(), |(b, _)| b.to_string())).unwrap_or_default();
                        Ok(json!({ "page": "export", "scene": scene, "format": format, "name": format!("{base}-export.{format}") }))
                    }
                }
            }
            "picture" => Ok(json!({ "page": "picture", "scale": args.get("scale").and_then(Value::as_u64).unwrap_or(1).clamp(1, 4), "name": "alidian-view.png" })),
            "report" => Ok(json!({ "page": "report", "name": "alidian-report.html" })),
            _ => Err("What to save is one of: measurements, drawing, result, grid, labels, label-files, project, clips, metrics, package, cloud, picture, report.".into()),
        };
        let file = match file {
            Ok(v) => v,
            Err(why) => return (Err(why), what),
        };
        let step = self.agent_step(agent, "save", &what);
        if let Some(name) = file["file"]["name"].as_str() {
            let said = format!("Made {name}.");
            self.agent_done(step, true, &said);
            self.step_says(step, format!("Saved {name}."));
            return (Ok(json!({ "step": step, "file": file["file"] })), what);
        }
        let mut plan = file;
        let name = plan["name"].as_str().unwrap_or("the file").to_string();
        let (done, fail) = match plan["page"].as_str() {
            Some("export") => (format!("Exported {name}."), "The export could not be made."),
            Some("report") => (format!("Saved {name}."), "The report could not be made."),
            _ => (format!("Saved {name}."), VIEW_UNREAD),
        };
        self.step_says(step, done);
        plan["step"] = json!(step);
        plan["fail"] = json!(fail);
        (Ok(plan), what)
    }

    /// The wall clock as a zip file's date and time.
    fn dos_now(&self) -> [u16; 2] {
        let (y, mo, d, h, mi, s) = crate::workflow::metrics::civil(self.wall_ms(), self.work.zone_minutes);
        crate::zip::dos_time(y, mo, d, h, mi, s)
    }

    pub(crate) fn agent_open(&mut self, args: &Value, agent: &str) -> (Result<Value, String>, String) {
        let files = args.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
        let what = format!("open {} file{}", files.len(), if files.len() == 1 { "" } else { "s" });
        if files.is_empty() || files.len() > MOST_FILES {
            return (Err(format!("An opening hands over 1 to {MOST_FILES} files.")), what);
        }
        let mut names = Vec::new();
        for f in &files {
            match (f.get("name").and_then(Value::as_str), f.get("size").and_then(Value::as_u64)) {
                (Some(name), Some(_)) if !name.trim().is_empty() && name.chars().count() <= 1024 => names.push(name.to_lowercase()),
                _ => return (Err("Each file is {\"name\", \"size\"}.".into()), what),
            }
        }
        const KINDS: [&str; 7] = ["cloud", "project", "labels", "orthophoto", "controls", "folder", "packages"];
        let ext = |n: &str| n.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
        // A project ends in .alidian, or in .datum when it was saved under the program's old name.
        let project_file = |n: &str| ["alidian", "datum"].contains(&ext(n).as_str());
        let kind = match args.get("as").and_then(Value::as_str) {
            Some(k) if KINDS.contains(&k) => k.to_string(),
            Some(_) => return (Err(format!("A file opens as one of: {}.", KINDS.join(", "))), what),
            None if names.iter().any(|n| n.contains('/')) => "folder".into(),
            None if names.iter().any(|n| ["pgw", "jgw", "jpgw", "jpegw", "pngw", "tfw", "wld"].contains(&ext(n).as_str())) => "orthophoto".into(),
            None if names.len() == 1 && project_file(&names[0]) => "project".into(),
            None => "cloud".into(),
        };
        // The page opens any .alidian file as a project, which replaces the
        // project: so one opens only as a project, at Full control.
        if kind != "project" && kind != "folder" && names.iter().any(|n| project_file(n)) {
            return (Err("A .alidian file is a project: open it with \"as\": \"project\", which needs Full control.".into()), what);
        }
        let effect = match kind.as_str() {
            "project" | "labels" => Effect::Destroy,
            _ => Effect::Edit,
        };
        let what = format!("{what} as {kind}");
        if let Err(why) = self.level_allows(effect, &format!("Opening as {kind} {}", if effect == Effect::Destroy { "replaces what is there" } else { "changes the project" })) {
            return (Err(why), what);
        }
        let fresh = args.get("fresh").and_then(Value::as_bool).unwrap_or(false);
        let step = self.agent_step(agent, "open", &what);
        if kind == "cloud" {
            // The clouds this opening makes are the agent's, as the page reports them.
            self.agents.opening.push_back(step);
            while self.agents.opening.len() > 64 {
                self.agents.opening.pop_front();
            }
        }
        let n = files.len();
        self.step_says(step, format!("Opened {n} file{} as {kind}.", if n == 1 { "" } else { "s" }));
        (Ok(json!({ "page": "open", "step": step, "as": kind, "fresh": fresh, "files": n, "fail": format!("The {kind} could not be opened.") })), what)
    }

    /// The project and the clips as they are, for a checkpoint.
    pub(crate) fn agent_checkpoint(&self) -> Value {
        json!({ "project": self.project_json(), "clips": self.clips_json() })
    }

    /// Put a checkpoint back, as one step: the results holding a cloud's
    /// put-back stay, so analysis.undo keeps working.
    pub(crate) fn agent_restore(&mut self, args: &Value) -> (Result<Value, String>, String) {
        let what = "restore a checkpoint".to_string();
        if let Err(why) = self.level_allows(Effect::Destroy, "Restoring a checkpoint replaces the project") {
            return (Err(why), what);
        }
        let project = args.get("project").and_then(Value::as_str).unwrap_or("");
        let clips = args.get("clips").and_then(Value::as_str).unwrap_or("[]");
        let keep: Vec<crate::analysis::session::AnalysisResult> = self.analyses.results.iter().filter(|r| r.undo.is_some()).cloned().collect();
        let log_before = self.agents.process.clone();
        if let Err(why) = self.project_load(project, true) {
            return (Err(format!("The checkpoint's project could not be read: {why}")), what);
        }
        // The checkpoint's log replaces this one; the steps since that made
        // point changes which stay (they are not in the project) are kept in it.
        let loaded = self.agents.process.clone();
        let since: Vec<super::process::ProcessEntry> = if log_before.starts_with(&loaded) {
            log_before.get(loaded.len()..).unwrap_or_default().to_vec()
        } else {
            let last = loaded.last().map_or(0, |e| e.at);
            log_before.into_iter().filter(|e| e.at > last).collect()
        };
        let kinds: Vec<String> = keep.iter().filter_map(|r| serde_json::to_value(&r.job).ok()?.get("kind")?.as_str().map(|k| format!("\"kind\":\"{k}\""))).collect();
        let stays = |e: &super::process::ProcessEntry| matches!(e.command.as_str(), "seg.paint" | "analysis.apply" | "analysis.undo") || (e.command == "analysis.run" && kinds.iter().any(|k| e.args.contains(k.as_str())));
        self.agents.process.extend(since.into_iter().filter(|e| stays(e)));
        let extra = self.agents.process.len().saturating_sub(super::process::LOG_KEPT);
        self.agents.process.drain(..extra);
        let mut kept = Vec::new();
        for r in keep {
            kept.push(r.id);
            match self.analyses.results.iter_mut().find(|x| x.id == r.id) {
                Some(slot) => *slot = r,
                None => self.analyses.results.push(r),
            }
        }
        self.analyses.results.sort_by_key(|r| r.id);
        let list = crate::export::clips_from_json(clips);
        self.next_clip = self.next_clip.max(list.iter().map(|c| c.id).max().unwrap_or(0));
        self.clips = list;
        self.touch_all(&["analysis", "clip"]);
        let note = "Point changes made since the checkpoint (classify, denoise, colours, moves) stay in the clouds; analysis.undo puts back the last four of each.";
        self.note_step("checkpoint.restore", &Value::Null, "Restored a checkpoint.");
        (Ok(json!({ "restored": true, "kept": kept, "note": note })), what)
    }
}
