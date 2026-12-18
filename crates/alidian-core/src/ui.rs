//! What the panels show. The page asks for a topic and gets JSON; each topic
//! has a revision number that changes when its content does, so the page only
//! fetches what moved. The page holds no state of its own beyond this.

use crate::cloud::Attrs;
use crate::color::Mode;
use crate::command;
use crate::keymap;
use crate::measure::Kind;
use crate::ramp;
use crate::session::Session;
use serde_json::{json, Value};

/// Every topic, in a fixed order.
pub const TOPICS: [&str; 21] = ["commands", "scene", "view", "settings", "status", "palette", "jobs", "look", "measure", "clip", "layout", "panels", "toolbar", "frames", "draw", "labels", "validation", "photo", "work", "analysis", "agents"];

/// The topics the panels are drawn from: when any of these changes, so do
/// the panels.
const PANEL_SOURCES: [&str; 13] = ["scene", "view", "jobs", "look", "measure", "clip", "settings", "frames", "draw", "labels", "work", "analysis", "agents"];

/// The topics the photo is worked out from.
const PHOTO_SOURCES: [&str; 3] = ["frames", "draw", "labels"];

/// The topics validation is worked out from.
const VALIDATION_SOURCES: [&str; 2] = ["draw", "labels"];

/// The topics the toolbar is drawn from.
const TOOLBAR_SOURCES: [&str; 5] = ["view", "measure", "commands", "palette", "draw"];

/// The command list overlay.
#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub query: String,
    pub selected: usize,
    /// Matching command ids, best first.
    pub items: Vec<&'static str>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum JobState {
    Reading,
    Ready,
    Failed,
}

/// A file being brought in.
pub struct Job {
    pub id: u32,
    pub name: String,
    pub state: JobState,
    pub progress: f32,
    pub points: u64,
    pub format: String,
    pub warnings: Vec<String>,
    pub message: String,
    /// Said beside a finished file, such as how it was opened.
    pub note: String,
    /// The scene the file became, while it is open.
    pub scene: Option<u32>,
    /// The file's size in bytes, when the page said.
    pub bytes: u64,
    /// How a text file's columns were read, and the roles chosen for the next reading.
    pub layout: Option<crate::io::TextLayout>,
    pub columns: Vec<String>,
}

/// How well a command matches a search, or `None` when it does not. Every
/// word of the search must appear somewhere; words that start a word of the
/// title count most.
fn score(spec: &command::Spec, query: &str) -> Option<u32> {
    let title = spec.title.to_lowercase();
    let rest = format!("{} {}", spec.group.to_lowercase(), spec.id);
    let mut total = if title.starts_with(query) { 10 } else { 0 };
    for word in query.split_whitespace() {
        total += if title.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word)) {
            3
        } else if title.contains(word) {
            2
        } else if rest.contains(word) {
            1
        } else {
            return None;
        };
    }
    Some(total)
}

impl Session {
    // --- revisions ----------------------------------------------------------

    pub(crate) fn touch(&mut self, topic: &str) {
        if let Some(i) = TOPICS.iter().position(|t| *t == topic) {
            self.revs[i] = self.revs[i].wrapping_add(1).max(1);
        }
    }

    pub(crate) fn touch_all(&mut self, topics: &[&str]) {
        for topic in topics {
            self.touch(topic);
        }
    }

    /// A number that changes whenever the topic's snapshot would. 0 for a
    /// topic that does not exist.
    pub fn revision(&self, topic: &str) -> u32 {
        // The panels and the toolbar show a bit of everything, so they change with it.
        let derived: Option<(u32, &[&str])> = match topic {
            "panels" => Some((self.panels_rev, &PANEL_SOURCES)),
            "toolbar" => Some((0, &TOOLBAR_SOURCES)),
            "validation" => Some((0, &VALIDATION_SOURCES)),
            "photo" => Some((0, &PHOTO_SOURCES)),
            _ => None,
        };
        if let Some((own, sources)) = derived {
            return sources.iter().fold(own, |sum, t| sum.wrapping_add(self.revision(t))).max(1);
        }
        TOPICS.iter().position(|t| *t == topic).map_or(0, |i| self.revs[i])
    }

    // --- the command list ---------------------------------------------------

    pub(crate) fn palette_set(&mut self, open: bool, query: &str) {
        self.palette.open = open;
        self.palette.query = query.to_string();
        self.palette.selected = 0;
        let needle = query.trim().to_lowercase();
        let mut ranked: Vec<(u32, usize, &'static str)> = command::all()
            .iter()
            .enumerate()
            .filter(|(_, spec)| spec.listed)
            .filter_map(|(at, spec)| Some((score(spec, &needle)?, at, spec.id)))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        self.palette.items = if open { ranked.into_iter().map(|r| r.2).collect() } else { Vec::new() };
        self.touch("palette");
    }

    pub(crate) fn palette_move(&mut self, delta: i64) {
        let last = self.palette.items.len().saturating_sub(1) as i64;
        self.palette.selected = (self.palette.selected as i64).saturating_add(delta).clamp(0, last) as usize;
        self.touch("palette");
    }

    // --- keys ---------------------------------------------------------------

    /// A key went down. `typing` is true when a text field has the focus.
    /// Returns true when the key was used, so the browser should not also
    /// act on it.
    pub fn key(&mut self, key: &str, code: &str, mods: u8, typing: bool) -> bool {
        let handled = self.key_event(key, code, mods, typing);
        // A key may have let go of the selection: the Draw list follows it.
        self.list_tidy();
        handled
    }

    fn key_event(&mut self, key: &str, code: &str, mods: u8, typing: bool) -> bool {
        self.someone_works();
        let Some(chord) = keymap::chord(key, code, mods) else {
            return false;
        };
        // A command waiting for a key takes the next one pressed outside a text field.
        if !typing {
            if let Some(id) = self.capturing.take() {
                self.panels_rev = self.panels_rev.wrapping_add(1);
                if chord != "Escape" {
                    match self.keymap.bind(id, &chord) {
                        Ok(()) => {
                            self.keys_changed();
                            let title = crate::command::find(id).map_or(id, |s| s.title);
                            self.say(&format!("{chord} now runs \u{201c}{title}\u{201d}."));
                        }
                        Err(message) => self.say(&message),
                    }
                }
                return true;
            }
        }
        if self.palette.open {
            let handled = match chord.as_str() {
                "Escape" => self.run("palette.close", &Value::Null),
                "ArrowDown" => self.run("palette.move", &json!({ "delta": 1 })),
                "ArrowUp" => self.run("palette.move", &json!({ "delta": -1 })),
                "Enter" => self.run("palette.run", &Value::Null),
                _ => Err(String::new()),
            };
            match handled {
                Ok(_) => return true,
                Err(message) if !message.is_empty() => {
                    self.say(&message);
                    return true;
                }
                Err(_) => {}
            }
            // The list is open but the page has not given its text field the
            // focus yet. Plain keys are still meant for the search, never for
            // a command.
            if !typing && mods & (keymap::CTRL | keymap::ALT | keymap::META) == 0 {
                let mut query = self.palette.query.clone();
                let mut chars = key.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => query.push(c),
                    _ if key == "Backspace" => {
                        query.pop();
                    }
                    _ => return false,
                }
                self.palette_set(true, &query);
                return true;
            }
        }
        // Keys belong to the text being typed, the command list's key apart:
        // Ctrl+Z in a field undoes typing, not the drawing.
        if typing && (mods & (keymap::CTRL | keymap::ALT | keymap::META) == 0 || self.keymap.resolve(&chord) != Some("palette.open")) {
            return false;
        }
        // A tool in hand takes Escape, Enter and Backspace first.
        if mods & (keymap::CTRL | keymap::ALT | keymap::META) == 0 && (self.draw_key(&chord) || self.tool_key(&chord)) {
            return true;
        }
        let Some(command) = self.keymap.resolve(&chord) else {
            return false;
        };
        if let Err(message) = self.run(command, &Value::Null) {
            self.say(&message);
        }
        true
    }

    /// Put a message on the status line.
    pub fn say(&mut self, message: &str) {
        self.message = message.to_string();
        self.touch("status");
    }

    // --- jobs ---------------------------------------------------------------

    /// A file has started to be read. Returns the job's id.
    pub fn job_begin(&mut self, name: &str) -> u32 {
        if !self.by_agent() {
            self.agents.user_changed = true;
        }
        self.next_job += 1;
        self.jobs.push(Job { id: self.next_job, name: name.to_string(), state: JobState::Reading, progress: 0.0, points: 0, format: String::new(), warnings: Vec::new(), message: String::new(), note: String::new(), scene: None, bytes: 0, layout: None, columns: Vec::new() });
        self.touch("jobs");
        // Whoever opens a file wants to see it being read.
        self.dock.show("files");
        self.touch("layout");
        self.next_job
    }

    /// Begin reading a file of `bytes` bytes, unless it is open here already
    /// (the same name and size): then it is brought into view and said, and
    /// nothing is read.
    pub fn job_begin_file(&mut self, name: &str, bytes: u64) -> Option<u32> {
        if bytes > 0 {
            let reading = self.jobs.iter().any(|j| j.state == JobState::Reading && j.name == name && j.bytes == bytes);
            let open = self.scenes().find(|(_, s)| s.name == name && s.bytes == bytes).map(|(id, _)| id);
            if reading || open.is_some() {
                self.say(&format!("{name} is open here already{}", if reading { ": it is being read." } else { "." }));
                if let Some(scene) = open {
                    self.scene_frame(scene);
                }
                return None;
            }
        }
        let id = self.job_begin(name);
        if let Some(job) = self.job_mut(id) {
            job.bytes = bytes;
        }
        Some(id)
    }

    fn job_mut(&mut self, id: u32) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|job| job.id == id)
    }

    pub fn job_progress(&mut self, id: u32, value: f32) {
        let value = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };
        if let Some(job) = self.job_mut(id) {
            job.progress = value;
            self.touch("jobs");
        }
    }

    /// The file became scene `scene`.
    pub fn job_ready(&mut self, id: u32, scene: u32, points: u64, format: &str, warnings: Vec<String>) {
        if let Some(bytes) = self.jobs.iter().find(|job| job.id == id).map(|job| job.bytes) {
            self.scene_bytes_set(scene, bytes);
        }
        if let Some(job) = self.job_mut(id) {
            job.scene = (scene != u32::MAX).then_some(scene);
            job.state = JobState::Ready;
            job.progress = 1.0;
            job.points = points;
            job.format = format.to_string();
            job.warnings = warnings;
            self.touch("jobs");
        }
    }

    /// How a text file's columns were read; its card then lets them be changed.
    pub fn job_layout(&mut self, id: u32, layout: crate::io::TextLayout) {
        if let Some(job) = self.job_mut(id) {
            job.columns = layout.roles.clone();
            job.layout = Some(layout);
            self.touch("jobs");
        }
    }

    /// Files to read again, each with the roles chosen for its columns.
    pub fn take_rereads(&mut self) -> Vec<(u32, Vec<String>)> {
        std::mem::take(&mut self.rereads)
    }

    /// Choose what a column of a text file holds, for its next reading.
    pub(crate) fn job_column(&mut self, id: u32, column: usize, role: &str) -> Result<(), String> {
        if !crate::io::COLUMN_ROLES.contains(&role) {
            return Err(format!("\"{role}\" is not something a column can hold."));
        }
        let job = self.job_mut(id).ok_or("That file is no longer listed.")?;
        let slot = job.columns.get_mut(column).ok_or("That file has no such column.")?;
        *slot = role.to_string();
        self.touch("jobs");
        Ok(())
    }

    /// Read a text file again with the columns chosen. The reading it had is closed first.
    pub(crate) fn job_reread(&mut self, id: u32) -> Result<(), String> {
        let job = self.jobs.iter().find(|j| j.id == id).ok_or("That file is no longer listed.")?;
        crate::io::XyzColumns::from_roles(&job.columns)?;
        let (roles, scene) = (job.columns.clone(), job.scene);
        if let Some(job) = self.job_mut(id) {
            job.scene = None;
            job.state = JobState::Reading;
            job.progress = 0.0;
            job.note.clear();
            job.warnings.clear();
        }
        if let Some(scene) = scene {
            self.scene_close(scene);
        }
        self.rereads.push((id, roles));
        self.touch("jobs");
        Ok(())
    }

    /// Say something about a finished file beside it.
    pub fn job_note(&mut self, id: u32, note: &str) {
        if let Some(job) = self.job_mut(id) {
            job.note = note.trim().to_string();
            self.touch("jobs");
        }
    }

    pub fn job_fail(&mut self, id: u32, message: &str) {
        if let Some(job) = self.job_mut(id) {
            job.state = JobState::Failed;
            job.message = message.to_string();
            self.touch("jobs");
        }
    }

    /// A job that made no scene, such as an export, finished. `note` says
    /// what came of it.
    pub fn job_done(&mut self, id: u32, points: u64, note: &str) {
        if let Some(job) = self.job_mut(id) {
            job.state = JobState::Ready;
            job.progress = 1.0;
            job.points = points;
            job.format = note.to_string();
            self.touch("jobs");
        }
    }

    pub(crate) fn job_dismiss(&mut self, id: u32) {
        let before = self.jobs.len();
        self.jobs.retain(|job| job.id != id);
        if self.jobs.len() != before {
            self.touch("jobs");
        }
    }

    // --- snapshots ----------------------------------------------------------

    fn command_json(&self, spec: &command::Spec) -> Value {
        json!({ "id": spec.id, "title": spec.title, "group": spec.group, "keys": self.keymap.keys_of(spec.id), "listed": spec.listed })
    }

    /// The content of a topic as JSON text; `null` for a topic that does not
    /// exist.
    pub fn snapshot(&self, topic: &str) -> String {
        let value = match topic {
            "commands" => Value::Array(command::all().iter().map(|spec| self.command_json(spec)).collect()),
            "scene" => {
                let scenes: Vec<Value> = self
                    .scenes()
                    .map(|(id, scene)| {
                        let attrs = scene.tree.attrs;
                        let size = [0, 1, 2].map(|k| scene.tree.max[k] - scene.tree.min[k]);
                        let t = &scene.tree;
                        // Where the cloud lies in the world (empty clouds have no place).
                        let (low, high) = if t.total > 0 { (json!([0, 1, 2].map(|k| t.origin[k] + f64::from(t.min[k]))), json!([0, 1, 2].map(|k| t.origin[k] + f64::from(t.max[k])))) } else { (Value::Null, Value::Null) };
                        json!({
                            "id": id,
                            "name": scene.name,
                            "points": scene.tree.total,
                            "size": size,
                            "low": low,
                            "high": high,
                            "attrs": {
                                "rgb": attrs.contains(Attrs::RGB),
                                "intensity": attrs.contains(Attrs::INTENSITY),
                                "class": attrs.contains(Attrs::CLASS),
                                "returns": attrs.contains(Attrs::RETURNS),
                            },
                        })
                    })
                    .collect();
                let total: u64 = self.scenes().map(|(_, s)| s.tree.total).sum();
                json!({ "scenes": scenes, "origin": self.origin(), "total": total })
            }
            "view" => json!({
                "style": self.style.name(),
                "preset": self.camera.preset().map(|p| p.name()),
                "split": self.layout.count,
                "linked": self.layout.linked,
                "grid": self.grid,
                "motion": self.motion,
                "ortho": self.camera.ortho,
                "budget": self.budget,
                "min_px": self.min_px,
                "point_px": self.point_px,
                "round_points": self.round_points,
            }),
            "settings" => serde_json::to_value(self.settings()).unwrap_or(Value::Null),
            "clip" => self.clip_snapshot(),
            "layout" => self.layout_snapshot(),
            "panels" => self.panels_snapshot(),
            "toolbar" => self.toolbar_snapshot(),
            "frames" => self.frames_snapshot(),
            "draw" => self.draw_snapshot(),
            "labels" => self.labels_snapshot(),
            "validation" => self.validation_snapshot(),
            "photo" => self.photo_snapshot(),
            "work" => self.work_snapshot(),
            "analysis" => self.analysis_snapshot(),
            "agents" => self.agents_snapshot(),
            "measure" => {
                let items: Vec<Value> = self
                    .measures
                    .iter()
                    .map(|m| {
                        let values: Vec<Value> = self.units.describe(m).into_iter().map(|(label, text)| json!({ "label": label, "text": text })).collect();
                        json!({ "id": m.id, "kind": m.kind.id(), "name": m.name, "values": values, "points": m.points })
                    })
                    .collect();
                let draft = match self.tool {
                    Some(kind) if !self.draft.is_empty() => json!({ "kind": kind.id(), "points": self.draft.len() }),
                    _ => Value::Null,
                };
                json!({
                    "tool": self.tool.map_or("select".to_string(), |kind| format!("measure.{}", kind.id())),
                    "hint": self.tool.map(|kind| kind.hint(self.draft.len())),
                    "draft": draft,
                    "items": items,
                    "kinds": Kind::ALL.map(|kind| json!({ "id": kind.id(), "title": kind.title() })),
                    "units": { "feet": self.units.feet, "decimals": self.units.decimals },
                })
            }
            "look" => {
                let (range, auto) = self.color_range();
                let modes: Vec<Value> = Mode::ALL.into_iter().map(|m| json!({ "id": m.id(), "title": m.title(), "available": self.mode_available(m) })).collect();
                let ramps: Vec<Value> = ramp::builtin().iter().map(|r| (r, true)).chain(self.ramps.iter().map(|r| (r, false))).map(|(r, builtin)| json!({ "name": r.name(), "stops": r.stops(), "builtin": builtin })).collect();
                json!({
                    "mode": self.mode.id(),
                    "modes": modes,
                    "uses_ramp": self.mode.uses_ramp(),
                    "ramp": self.ramp,
                    "ramps": ramps,
                    "range": { "min": range[0], "max": range[1], "auto": auto, "unit": self.mode.unit() },
                    "single": self.single,
                    "edl": self.edl,
                    "adaptive": self.adaptive,
                    "theme": self.theme,
                })
            }
            "status" => json!({
                "drawn": self.drawn_points(),
                "loading": self.loading(),
                "held_mb": (self.cpu_bytes() >> 20),
                "message": self.message,
                "work": match self.agents_status() {
                    Some(agent) => format!("{} · {agent}", self.work_status()),
                    None => self.work_status(),
                },
            }),
            "palette" => json!({
                "open": self.palette.open,
                "query": self.palette.query,
                "selected": self.palette.selected,
                "items": self.palette.items.iter().filter_map(|id| command::find(id)).map(|spec| self.command_json(spec)).collect::<Vec<_>>(),
            }),
            "jobs" => Value::Array(
                self.jobs
                    .iter()
                    .map(|job| {
                        let state = match job.state {
                            JobState::Reading => "reading",
                            JobState::Ready => "ready",
                            JobState::Failed => "failed",
                        };
                        json!({ "id": job.id, "name": job.name, "state": state, "progress": job.progress, "points": job.points, "format": job.format, "warnings": job.warnings, "message": job.message, "note": job.note })
                    })
                    .collect(),
            ),
            _ => Value::Null,
        };
        value.to_string()
    }
}
