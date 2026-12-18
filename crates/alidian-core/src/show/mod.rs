//! Watch mode: what an agent does is shown as it happens. The project
//! changes at once; this module only paints. It reads what each agent scope
//! changed (the drawing history's journal, measurements, clouds whose points
//! changed, a surface shown), turns it into timed effects, lets the view
//! follow, and keeps a pointer and a caption for each agent. Nothing here is
//! saved, and nothing here changes what an agent's call does or answers.

mod effect;
mod points;

pub use points::PointFx;

use crate::camera::Camera;
use crate::draw::history::Touched;
use crate::draw::{Object, ObjectId, Shape};
use crate::measure::{Kind, Pen};
use crate::session::Session;
use effect::Effect;
use glam::{DVec3, Vec3};
use points::{Fresh, PointRun, Target};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// How long the view takes to follow, in milliseconds.
pub const FOLLOW_MS: f32 = 650.0;
/// Effects never start later than this after the work they show.
pub const MOST_BEHIND_MS: f64 = 1500.0;
/// Between the starts of two groups of effects.
pub const STAGGER_MS: f64 = 180.0;
/// After an agent moves the view itself, following waits this long.
pub const QUIET_MS: f64 = 2500.0;
/// The pointer and the caption stay this long after an agent's last call.
pub const LINGER_MS: f64 = 6000.0;
/// And fade over this long.
pub const FADE_MS: f64 = 600.0;
/// More objects than this in one step grow together, once.
pub const BULK: usize = 24;
/// Pointers shown at once.
pub const MOST_CURSORS: usize = 4;
/// Effects playing or waiting at once; past this the oldest finish at once.
pub const MOST_EFFECTS: usize = 400;
/// Line pieces a step's effects may draw; past this the step shows at once.
pub const MOST_PIECES: usize = 40_000;
/// Floats `show_hud` gives: the pointers' count, four pointers of seven, the caption's three.
pub const HUD_LEN: usize = 1 + MOST_CURSORS * 7 + 3;

/// Agents' colours, told apart on dark and light.
const COLOURS: [[u8; 3]; 6] = [[232, 130, 90], [90, 180, 232], [156, 124, 240], [90, 209, 154], [232, 90, 140], [232, 198, 90]];

/// An agent's pointer.
#[derive(Clone, Debug)]
pub(crate) struct Cursor {
    /// The agent's name as it gave it, and as shown.
    pub agent: String,
    pub shown: String,
    pub rgb: [u8; 3],
    /// Where it is and where it is going, in world coordinates.
    pub pos: Option<DVec3>,
    pub target: Option<DVec3>,
    /// The agent's last call, in session milliseconds.
    pub last: f64,
    /// Clicks made, so the page can ripple each new one.
    pub clicks: u32,
}

/// What the caption says.
#[derive(Clone, Debug, Default)]
pub(crate) struct Caption {
    pub cursor: Option<usize>,
    pub text: String,
    pub at: f64,
    /// An analysis whose progress is shown.
    pub job: Option<u32>,
}

/// What the session was like when an agent's call began.
pub(crate) struct Begin {
    camera: Camera,
    glide_to: Option<Camera>,
    measures: Vec<(u64, Kind, Vec<[f64; 3]>)>,
}

/// The show's state. None of it is saved.
#[derive(Default)]
pub struct Show {
    pub(crate) effects: Vec<Effect>,
    pub(crate) point: Option<PointRun>,
    /// When a surface an agent showed started to rise.
    pub(crate) rise: Option<f64>,
    pub(crate) fresh: Option<Fresh>,
    pub(crate) fresh_rev: u64,
    pub(crate) cursors: Vec<Cursor>,
    pub(crate) caption: Caption,
    /// The user took the view: following waits for the Follow chip.
    pub(crate) paused: bool,
    /// When the view, following, arrives.
    pub(crate) arrive: f64,
    /// When the last group of effects starts.
    pub(crate) tail: f64,
    /// Following waits until then (an agent moved the view itself).
    pub(crate) quiet_until: f64,
    /// The camera an agent last looked through, and whether the view has
    /// followed since: its pointer actions act on that camera.
    pub(crate) seen: Option<Camera>,
    pub(crate) moved: bool,
    /// Clouds whose points changed, and a surface shown, in this scope.
    pub(crate) touched: BTreeSet<u32>,
    pub(crate) surface: bool,
    /// Draw a frame with no effect at all (a picture being taken).
    pub(crate) clean: bool,
    /// Changes when what `show_text` says changes.
    pub(crate) rev: u32,
    /// The step an agent's analysis was asked for in, by the analysis.
    pub(crate) job_steps: BTreeMap<u32, u64>,
    /// The last glide was the view following.
    pub(crate) following: bool,
    /// An analysis an agent's call just asked for: its progress goes in the caption.
    pub(crate) pending_job: Option<u32>,
    /// The project is in a tab behind: nothing of it is shown.
    pub(crate) behind: bool,
}

/// The colour an agent is shown in, when no other agent has it.
pub(crate) fn agent_rgb(name: &str) -> [u8; 3] {
    COLOURS[(hash(name) % COLOURS.len() as u64) as usize]
}

/// A name as the pointer shows it: "claude-code" reads "Claude Code".
pub(crate) fn shown_name(name: &str) -> String {
    if name.chars().any(char::is_uppercase) || !name.contains(['-', '_']) {
        return name.to_string();
    }
    name.split(['-', '_']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    }).collect::<Vec<_>>().join(" ")
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// The box around some points.
fn bounds(points: impl IntoIterator<Item = DVec3>) -> Option<(DVec3, DVec3)> {
    points.into_iter().filter(|p| p.is_finite()).fold(None, |b, p| Some(match b {
        None => (p, p),
        Some((lo, hi)) => (lo.min(p), hi.max(p)),
    }))
}

fn join(a: Option<(DVec3, DVec3)>, b: Option<(DVec3, DVec3)>) -> Option<(DVec3, DVec3)> {
    match (a, b) {
        (Some((a0, a1)), Some((b0, b1))) => Some((a0.min(b0), a1.max(b1))),
        (a, None) => a,
        (None, b) => b,
    }
}

/// Ease in and out.
pub(crate) fn smooth(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Session {
    // --- whether there is anything to show ----------------------------------------

    /// Effects are made: agents allowed, Watch on, the tab in sight.
    pub(crate) fn show_live(&self) -> bool {
        let a = &self.agents;
        a.settings.allow && a.settings.watch && !a.hidden && !self.show.behind
    }

    /// The project went to a tab behind (its show ends), or came in front.
    pub(crate) fn show_behind(&mut self, behind: bool) {
        if behind {
            self.show_reset();
            self.glide = None;
            self.drag = None;
        }
        self.show.behind = behind;
        self.show.rev = self.show.rev.wrapping_add(1);
    }

    /// The call being carried out is an agent's (or its analysis's result, or its recipe's step).
    pub(crate) fn by_agent(&self) -> bool {
        self.agents.current.is_some() || self.agents.acting.as_ref().is_some_and(|a| a.1)
    }

    /// Drop everything the show holds: Watch went off, or the tab was hidden.
    pub(crate) fn show_reset(&mut self) {
        let s = &mut self.show;
        s.effects.clear();
        s.point = None;
        s.rise = None;
        s.caption = Caption::default();
        s.cursors.clear();
        s.paused = false;
        s.rev = s.rev.wrapping_add(1);
    }

    // --- scopes ------------------------------------------------------------------------

    /// Note how things stand as an agent's call begins. What changed before
    /// it (the user's work since the last frame) is not the agent's: it goes.
    pub(crate) fn show_begin(&mut self) -> Begin {
        self.show_forget();
        Begin {
            camera: self.camera.clone(),
            glide_to: self.glide.as_ref().map(|g| g.to.clone()),
            measures: self.measures.iter().map(|m| (m.id, m.kind, m.points.clone())).collect(),
        }
    }

    /// What the user did since the last frame is not shown: it is read and dropped.
    pub(crate) fn show_drop_user(&mut self) {
        if !self.by_agent() {
            self.show_forget();
        }
    }

    /// Drop what has changed so far, unshown.
    pub(crate) fn show_forget(&mut self) {
        let _ = self.drawing.history.take_journal();
        self.show.touched.clear();
        self.show.surface = false;
    }

    /// The pointer of an agent, made the first time it is needed.
    fn cursor_of(&mut self, agent: &str) -> usize {
        if let Some(i) = self.show.cursors.iter().position(|c| c.agent == agent) {
            return i;
        }
        if self.show.cursors.len() >= MOST_CURSORS {
            // The pointer longest idle makes room.
            let oldest = self.show.cursors.iter().enumerate().min_by(|a, b| a.1.last.total_cmp(&b.1.last)).map_or(0, |(i, _)| i);
            self.show.cursors.remove(oldest);
            self.show.effects.retain(|e| e.cursor != oldest);
            for e in &mut self.show.effects {
                if e.cursor > oldest {
                    e.cursor -= 1;
                }
            }
            self.show.caption.cursor = None;
        }
        let taken: Vec<[u8; 3]> = self.show.cursors.iter().map(|c| c.rgb).collect();
        let first = (hash(agent) % COLOURS.len() as u64) as usize;
        let rgb = (0..COLOURS.len()).map(|k| COLOURS[(first + k) % COLOURS.len()]).find(|c| !taken.contains(c)).unwrap_or(COLOURS[first]);
        self.show.cursors.push(Cursor { agent: agent.to_string(), shown: shown_name(agent), rgb, pos: None, target: None, last: self.clock_ms, clicks: 0 });
        self.show.rev = self.show.rev.wrapping_add(1);
        self.show.cursors.len() - 1
    }

    /// An agent called: its pointer and the caption stay up.
    pub(crate) fn show_active(&mut self, agent: &str) {
        if !self.show_live() {
            return;
        }
        let i = self.cursor_of(agent);
        self.show.cursors[i].last = self.clock_ms;
    }

    /// Say in the caption what an agent is doing.
    pub(crate) fn show_say(&mut self, agent: &str, text: &str, job: Option<u32>) {
        if !self.show_live() || text.trim().is_empty() {
            return;
        }
        let i = self.cursor_of(agent);
        self.show.cursors[i].last = self.clock_ms;
        self.show.caption = Caption { cursor: Some(i), text: text.chars().take(160).collect(), at: self.clock_ms, job };
        self.show.rev = self.show.rev.wrapping_add(1);
    }

    /// An agent's call ended: show what it changed. `begin` is how things
    /// stood when it began; `step` the step it is listed as.
    pub(crate) fn show_end(&mut self, agent: &str, tool: &str, begin: Option<Begin>, step: Option<u64>) {
        let journal = self.drawing.history.take_journal();
        let touched = std::mem::take(&mut self.show.touched);
        let surface = std::mem::take(&mut self.show.surface);
        if !self.show_live() {
            return;
        }
        self.show_active(agent);
        let cursor = self.cursor_of(agent);
        let mut measures_made = Vec::new();
        let mut measures_gone = Vec::new();
        if let Some(begin) = &begin {
            // An agent that moved the view itself is not fought.
            let after_to = self.glide.as_ref().map(|g| g.to.clone());
            // (A look settles the view where it was going; a pointer action looks after itself.)
            let moved = !matches!(tool, "pointer" | "look") && (self.camera != begin.camera || after_to != begin.glide_to);
            if moved && !self.show.following {
                self.show.quiet_until = self.clock_ms + QUIET_MS;
                self.show.seen = None;
                self.show.moved = false;
            }
            let had: BTreeSet<u64> = begin.measures.iter().map(|m| m.0).collect();
            let has: BTreeSet<u64> = self.measures.iter().map(|m| m.id).collect();
            measures_made = self.measures.iter().filter(|m| !had.contains(&m.id)).map(|m| (m.kind, m.points.clone())).collect();
            measures_gone = begin.measures.iter().filter(|m| !has.contains(&m.0)).map(|m| (m.1, m.2.clone())).collect();
        }
        let (focus, ids) = self.show_changes(cursor, journal, measures_made, measures_gone, &touched, None);
        if surface {
            self.show.rise = Some(self.clock_ms);
        }
        self.show_mark_step(step, focus, ids);
    }

    /// Keep with a step where it worked and what it made, for locating it later.
    fn show_mark_step(&mut self, step: Option<u64>, focus: Option<(DVec3, DVec3)>, ids: Vec<ObjectId>) {
        let (Some(step), Some((lo, hi))) = (step, focus) else {
            return;
        };
        if let Some(row) = self.agents.steps.iter_mut().find(|r| r.id == step) {
            row.focus = Some([lo.to_array(), hi.to_array()]);
            row.objects = ids.into_iter().take(50).collect();
            self.touch("agents");
        }
    }

    /// The colour behind the cloud.
    fn background(&self) -> [f32; 3] {
        if self.theme == "light" {
            [236.0 / 255.0, 238.0 / 255.0, 241.0 / 255.0]
        } else {
            [11.0 / 255.0, 13.0 / 255.0, 16.0 / 255.0]
        }
    }

    /// An analysis an agent asked for ended: show what its result changed.
    pub(crate) fn show_result(&mut self, job: u32, kind: Option<&crate::analysis::Job>) {
        let step = self.show.job_steps.remove(&job);
        let journal = self.drawing.history.take_journal();
        let touched = std::mem::take(&mut self.show.touched);
        let surface = std::mem::take(&mut self.show.surface);
        let Some((agent, true)) = self.agents.acting.clone() else {
            return;
        };
        if !self.show_live() {
            return;
        }
        let cursor = self.cursor_of(&agent);
        self.show.cursors[cursor].last = self.clock_ms;
        let (focus, ids) = self.show_changes(cursor, journal, Vec::new(), Vec::new(), &touched, kind);
        if surface {
            self.show.rise = Some(self.clock_ms);
        }
        self.show_mark_step(step, focus, ids);
        if self.show.caption.job == Some(job) {
            self.show.caption.job = None;
            self.show.caption.at = self.clock_ms;
            self.show.rev = self.show.rev.wrapping_add(1);
        }
    }

    /// A recipe step run for an agent ended.
    pub(crate) fn show_recipe_step(&mut self) {
        match self.agents.acting.clone() {
            Some((agent, true)) => self.show_end(&agent, "recipe", None, None),
            _ => self.show_drop_user(),
        }
    }

    /// A cloud an agent opened: it materialises from its middle.
    pub(crate) fn show_opened(&mut self, agent: &str, scene: u32) {
        if !self.show_live() {
            return;
        }
        let cursor = self.cursor_of(agent);
        self.show.cursors[cursor].last = self.clock_ms;
        if let Some((lo, hi)) = self.scene_box(scene) {
            let start = self.show_slot(Some((lo, hi)));
            self.show.point = Some(PointRun::sweep(lo, hi, start, Target::All, self.show_glow(cursor), 1.0, true, self.motion));
            self.show.cursors[cursor].target = Some((lo + hi) * 0.5);
        }
    }

    /// The box of a cloud, in world coordinates.
    pub(crate) fn scene_box(&self, scene: u32) -> Option<(DVec3, DVec3)> {
        let s = self.scene(scene)?;
        if s.tree.nodes.is_empty() {
            return None;
        }
        let o = DVec3::from(s.tree.origin);
        Some((o + DVec3::from(s.tree.min.map(f64::from)), o + DVec3::from(s.tree.max.map(f64::from))))
    }

    fn show_glow(&self, cursor: usize) -> [u8; 3] {
        self.show.cursors.get(cursor).map_or([255, 255, 255], |c| c.rgb)
    }

    /// Turn what a scope changed into effects; the box around it all comes
    /// back, with the objects made or changed.
    fn show_changes(&mut self, cursor: usize, journal: Vec<Touched>, made: Vec<(Kind, Vec<[f64; 3]>)>, gone: Vec<(Kind, Vec<[f64; 3]>)>, touched: &BTreeSet<u32>, job: Option<&crate::analysis::Job>) -> (Option<(DVec3, DVec3)>, Vec<ObjectId>) {
        // Each object once: as it was before the scope and as it is after.
        let mut objects: BTreeMap<ObjectId, (Option<Object>, Option<Object>)> = BTreeMap::new();
        let mut order: Vec<ObjectId> = Vec::new();
        let mut painted: BTreeMap<String, (Vec<u32>, usize)> = BTreeMap::new();
        for t in journal {
            match t {
                Touched::Object { before, after } => {
                    let Some(id) = before.as_ref().or(after.as_ref()).map(|o| o.id.clone()) else {
                        continue;
                    };
                    match objects.get_mut(&id) {
                        Some(entry) => entry.1 = after,
                        None => {
                            order.push(id.clone());
                            objects.insert(id, (before, after));
                        }
                    }
                }
                Touched::Points { scan, indices, count } => {
                    let entry = painted.entry(scan).or_default();
                    entry.0.extend(indices);
                    entry.1 += count;
                }
            }
        }
        let mut focus = None;
        let mut planned: Vec<Effect> = Vec::new();
        let mut made_ids = Vec::new();
        let changed: Vec<(Option<Object>, Option<Object>)> = order.iter().filter_map(|id| objects.remove(id)).filter(|(b, a)| b != a).collect();
        let bulk = changed.iter().filter(|(_, a)| a.is_some()).count() + made.len() > BULK;
        for (before, after) in &changed {
            match (before, after) {
                (None, Some(o)) => {
                    let (rgba, fill) = self.object_colours(o);
                    let shape = self.shape_now(o).into_owned();
                    planned.push(Effect::draw(&shape, rgba, fill, Some(o.id.clone()), cursor, bulk));
                    made_ids.push(o.id.clone());
                }
                (Some(old), Some(o)) => {
                    let (rgba, _) = self.object_colours(o);
                    if old.shape != o.shape {
                        planned.push(Effect::ghost(&self.shape_now(old), [rgba[0], rgba[1], rgba[2], 150], cursor, false));
                    }
                    if !bulk {
                        planned.push(Effect::pulse(&self.shape_now(o), rgba, cursor));
                    }
                    made_ids.push(o.id.clone());
                }
                (Some(old), None) => planned.push(Effect::ghost(&self.shape_now(old), [255, 96, 96, 230], cursor, true)),
                (None, None) => {}
            }
            for o in [before, after].into_iter().flatten() {
                focus = join(focus, bounds(crate::draw::corners(&self.shape_now(o))));
            }
        }
        for (kind, points) in &made {
            planned.push(Effect::measure(*kind, points, cursor, bulk));
            focus = join(focus, bounds(points.iter().map(|p| DVec3::from(*p))));
        }
        for (kind, points) in &gone {
            planned.push(Effect::ghost(&Effect::measure_shape(*kind, points), [255, 96, 96, 230], cursor, true));
            focus = join(focus, bounds(points.iter().map(|p| DVec3::from(*p))));
        }
        // Too much to draw piece by piece: shown as it is.
        if planned.iter().map(Effect::pieces).sum::<usize>() > MOST_PIECES {
            planned.clear();
        }
        // Painted points: a front runs through them.
        let mut point_run = None;
        for (scan, (mut indices, count)) in painted {
            let Some(scene) = self.scenes().map(|(id, _)| id).find(|id| self.scan_key(*id).is_some_and(|(k, _)| k == scan)) else {
                continue;
            };
            indices.sort_unstable();
            indices.dedup();
            let glow = self.paint_glow(scene, &indices);
            let fresh = Fresh::new(scene, indices, count);
            let found = fresh.as_ref().and_then(|f| self.fresh_box(f));
            match (fresh, found) {
                (Some(fresh), Some((lo, hi, middle))) => {
                    focus = join(focus, Some((lo, hi)));
                    self.show.fresh_rev = self.show.fresh_rev.wrapping_add(1);
                    self.show.fresh = Some(fresh);
                    point_run = Some(PointRun::paint(lo, hi, middle, glow, self.motion));
                }
                _ => {
                    if let Some((lo, hi)) = self.scene_box(scene) {
                        focus = join(focus, Some((lo, hi)));
                        point_run = Some(PointRun::sweep(lo, hi, 0.0, Target::All, glow, 0.5, false, self.motion));
                    }
                }
            }
        }
        // Clouds whose points changed: a wave sweeps them.
        for &scene in touched {
            let Some((lo, hi)) = self.scene_box(scene) else {
                continue;
            };
            focus = join(focus, Some((lo, hi)));
            let glow = self.show_glow(cursor);
            point_run = Some(match job {
                Some(crate::analysis::Job::Denoise { .. }) => PointRun::sweep(lo, hi, 0.0, Target::Classes(points::mask(&[7, 18])), [255, 70, 70], 0.0, false, self.motion),
                Some(crate::analysis::Job::Move { .. }) | Some(crate::analysis::Job::Georef { .. }) | Some(crate::analysis::Job::Convert { .. }) => PointRun::sweep(lo, hi, 0.0, Target::All, glow, 1.0, true, self.motion),
                _ => PointRun::sweep(lo, hi, 0.0, Target::All, [255, 255, 255], 0.55, false, self.motion),
            });
        }
        if planned.is_empty() && point_run.is_none() {
            return (focus, made_ids);
        }
        let start = self.show_slot(focus);
        for mut e in planned {
            e.start = start;
            self.show.effects.push(e);
        }
        if let Some(mut run) = point_run {
            run.start = start;
            self.show.point = Some(run);
        }
        let excess = self.show.effects.len().saturating_sub(MOST_EFFECTS);
        if excess > 0 {
            self.show.effects.drain(..excess);
        }
        if let Some((lo, hi)) = focus {
            self.show.cursors[cursor].target = Some((lo + hi) * 0.5);
        }
        (focus, made_ids)
    }

    /// The colour of an object's lines and of its fill.
    fn object_colours(&self, o: &Object) -> ([u8; 4], [u8; 4]) {
        match self.class_of(o) {
            Some(c) => ([c.color[0], c.color[1], c.color[2], 255], [c.color[0], c.color[1], c.color[2], 60]),
            None => match o.shape {
                Shape::Polyline { .. } => (crate::draw::LINE_RGBA, [0; 4]),
                Shape::Polygon { .. } => (crate::draw::POLY_RGBA, crate::draw::POLY_FILL_RGBA),
                Shape::Cuboid { .. } => (crate::draw::BOX_RGBA, [0; 4]),
            },
        }
    }

    /// The colour painted points glow in: their label's, made brighter.
    fn paint_glow(&self, scene: u32, indices: &[u32]) -> [u8; 3] {
        let painted = self.drawing.objects.painted();
        let code = self.scan_key(scene).and_then(|(scan, _)| indices.first().map(|i| painted.get(&scan, *i)));
        let colour = code.filter(|c| *c > 0).and_then(|c| painted.label_of(c)).and_then(|id| self.labels.taxonomy.find(id)).map_or([255, 255, 255], |c| c.color);
        colour.map(|c| (u16::from(c) + (255 - u16::from(c)) / 2) as u8)
    }

    /// The box and middle of the painted points held now; none when none is held.
    fn fresh_box(&self, fresh: &Fresh) -> Option<(DVec3, DVec3, DVec3)> {
        let s = self.scene(fresh.scene)?;
        let o = DVec3::from(s.tree.origin);
        let mut sum = DVec3::ZERO;
        let mut n = 0u64;
        let mut b = None;
        for key in self.loaded_keys().into_iter().filter(|k| crate::session::split_key(*k).0 == fresh.scene) {
            let Some(held) = self.node(key) else {
                continue;
            };
            for (p, i) in held.points.pos.iter().zip(&held.points.index) {
                if fresh.holds(*i) {
                    let w = o + DVec3::new(f64::from(p[0]), f64::from(p[1]), f64::from(p[2]));
                    sum += w;
                    n += 1;
                    b = join(b, Some((w, w)));
                }
            }
        }
        let (lo, hi) = b?;
        Some((lo, hi, sum / n.max(1) as f64))
    }

    /// When a new group of effects starts: once the view has arrived, after
    /// the group before it, and never far behind the work. The view goes to
    /// `focus` first when it should.
    fn show_slot(&mut self, focus: Option<(DVec3, DVec3)>) -> f64 {
        let now = self.clock_ms;
        if let Some((lo, hi)) = focus {
            self.follow_to(lo, hi);
        }
        let mut start = now.max(self.show.arrive).max(self.show.tail + STAGGER_MS);
        if start > now + MOST_BEHIND_MS {
            start = now + MOST_BEHIND_MS;
        }
        self.show.tail = start;
        start
    }

    // --- following -------------------------------------------------------------------

    /// The camera the view is going to, or is at.
    fn camera_goal(&self) -> Camera {
        self.glide.as_ref().map_or_else(|| self.camera.clone(), |g| g.to.clone())
    }

    fn main_aspect(&self) -> f32 {
        let r = crate::views::rects(self.layout.count, self.canvas.0, self.canvas.1);
        r.first().map_or(1.0, |r| r[2] / r[3].max(1.0))
    }

    /// Where the view should go to show a box comfortably, or `None` when it shows it already.
    pub(crate) fn follow_goal(&self, lo: DVec3, hi: DVec3) -> Option<Camera> {
        let goal = self.camera_goal();
        let aspect = self.main_aspect();
        let (a, b) = (self.to_local(lo.to_array()), self.to_local(hi.to_array()));
        if !(a.is_finite() && b.is_finite()) {
            return None;
        }
        let corners: Vec<Vec3> = (0..8).map(|k| Vec3::new(if k & 1 == 0 { a.x } else { b.x }, if k & 2 == 0 { a.y } else { b.y }, if k & 4 == 0 { a.z } else { b.z })).collect();
        let seen = |camera: &Camera, margin: f32| -> Option<f32> {
            let mut v_lo = f32::MAX;
            let mut v_hi = f32::MIN;
            for c in &corners {
                let (u, v) = camera.project(*c, aspect)?;
                if !(margin..=1.0 - margin).contains(&u) || !(margin..=1.0 - margin).contains(&v) {
                    return None;
                }
                v_lo = v_lo.min(v);
                v_hi = v_hi.max(v);
            }
            Some(v_hi - v_lo)
        };
        let radius = ((b - a).length() * 0.5).max(0.5);
        let mut to = goal.clone();
        match seen(&goal, 0.1) {
            // In view and big enough to see: stay.
            Some(size) if size >= 0.025 || radius * 2.0 >= goal.half_height() * 2.0 * 0.025 => return None,
            // In view, too small: come closer.
            Some(_) => to.fit(a - Vec3::splat(radius * 1.2), b + Vec3::splat(radius * 1.2)),
            None => {
                // Slide over at the same distance when it fits there; otherwise frame it.
                to.target = (a + b) * 0.5;
                if seen(&to, 0.08).is_none() {
                    to.fit(a - Vec3::splat(radius * 1.2), b + Vec3::splat(radius * 1.2));
                }
            }
        }
        to.span = to.span.max(goal.span);
        Some(to)
    }

    /// Glide the view to show a box, unless following is off, paused or waiting.
    fn follow_to(&mut self, lo: DVec3, hi: DVec3) {
        let s = &self.show;
        if !self.agents.settings.follow || s.paused || self.clock_ms < s.quiet_until {
            return;
        }
        let Some(to) = self.follow_goal(lo, hi) else {
            return;
        };
        if self.motion {
            self.glide = Some(crate::nav::Glide::follow(self.camera.clone(), to, FOLLOW_MS));
            self.show.arrive = self.clock_ms + f64::from(FOLLOW_MS);
        } else {
            self.glide = None;
            self.camera = to;
            self.view_moved();
        }
        self.show.following = true;
        if self.show.seen.is_some() {
            self.show.moved = true;
        }
    }

    /// The user took the view: following waits for the Follow chip.
    pub(crate) fn show_user_view(&mut self) {
        if self.by_agent() || !self.show_live() || !self.agents.settings.follow || self.show.paused {
            return;
        }
        if self.show.cursors.iter().any(|c| self.clock_ms - c.last < LINGER_MS) {
            self.show.paused = true;
            self.show.rev = self.show.rev.wrapping_add(1);
        }
        // An agent's picture from before no longer matches what the user made of the view.
        self.show.seen = None;
        self.show.moved = false;
    }

    /// A glide that was not the view following began.
    pub(crate) fn show_glide_started(&mut self) {
        self.show.following = false;
    }

    // --- an agent's view stays its own -----------------------------------------------------

    /// An agent looks: the view settles where it is going, and that is what
    /// the agent sees and later clicks on.
    pub(crate) fn show_look(&mut self) {
        if let Some(g) = self.glide.take() {
            self.camera = g.to;
            self.view_moved();
        }
        self.show.seen = Some(self.camera.clone());
        self.show.moved = false;
    }

    /// The camera an agent's pointer action acts on, when the view followed
    /// since the agent last looked; `None` when it acts on the view as it is.
    pub(crate) fn show_agent_camera(&self) -> Option<Camera> {
        match (&self.show.seen, self.show.moved) {
            (Some(seen), true) => Some(seen.clone()),
            _ => None,
        }
    }

    // --- time ----------------------------------------------------------------------------

    /// Let time pass: pointers move, finished effects go.
    pub(crate) fn show_tick(&mut self, dt_ms: f32) {
        let now = self.clock_ms;
        if self.glide.is_none() {
            self.show.following = false;
        }
        self.show.effects.retain(|e| e.end() > now);
        if self.show.point.as_ref().is_some_and(|p| p.end() <= now) {
            self.show.point = None;
        }
        if self.show.rise.is_some_and(|r| now - r > points::RISE_MS) {
            self.show.rise = None;
        }
        // Each pointer rides the tip of what it is drawing, else goes where it last worked.
        let tips: Vec<Option<DVec3>> = (0..self.show.cursors.len()).map(|i| self.show.effects.iter().filter(|e| e.cursor == i).find_map(|e| e.tip(now))).collect();
        let k = if dt_ms.is_finite() && dt_ms > 0.0 { 1.0 - (-f64::from(dt_ms) / 90.0).exp() } else { 0.0 };
        for (c, tip) in self.show.cursors.iter_mut().zip(tips) {
            if let Some(tip) = tip {
                c.target = Some(tip);
            }
            match (c.pos, c.target) {
                (None, Some(t)) => c.pos = Some(t),
                (Some(p), Some(t)) => c.pos = Some(p + (t - p) * k),
                _ => {}
            }
        }
    }

    // --- what is drawn ---------------------------------------------------------------------

    /// Whether an object is hidden while it draws itself in.
    pub(crate) fn show_hides(&self, id: &ObjectId) -> bool {
        !self.show.clean && self.motion && self.show.effects.iter().any(|e| e.hides.as_ref() == Some(id) && e.drawing(self.clock_ms))
    }

    /// The effects drawn over one view, on top of everything else.
    pub(crate) fn show_view_overlay(&self, view: usize) -> crate::gizmo::Overlay {
        let Some(port) = self.viewports().get(view) else {
            return crate::gizmo::Overlay::default();
        };
        let mut pen = Pen::new(&port.camera, port.rect[3]);
        self.show_overlay(&mut pen);
        pen.finish()
    }

    /// The effects drawn with a pen.
    pub(crate) fn show_overlay(&self, pen: &mut Pen) {
        if self.show.clean || !self.show_live() {
            return;
        }
        let now = self.clock_ms;
        let local = |p: DVec3| self.to_local(p.to_array());
        for e in &self.show.effects {
            e.paint(pen, now, &local, self.motion);
        }
        if let Some(run) = &self.show.point {
            run.ring(pen, now, &local);
        }
    }

    /// The point effect for this frame, in session coordinates.
    pub fn point_fx(&self) -> PointFx {
        match (&self.show.point, self.show.clean || !self.show_live()) {
            (Some(run), false) => run.frame(self.clock_ms, &|p| self.to_local(p.to_array()), self.background()),
            _ => PointFx::default(),
        }
    }

    /// How far a surface an agent showed has risen: 1 when it is in place.
    pub fn surface_rise(&self) -> f32 {
        match self.show.rise {
            Some(at) if !self.show.clean && self.show_live() && self.motion => smooth((self.clock_ms - at) / points::RISE_MS) as f32,
            _ => 1.0,
        }
    }

    /// Changes when the painted points marked for the show change.
    pub fn fresh_rev(&self) -> u64 {
        self.show.fresh_rev
    }

    /// Mark a part's painted points (bit 31 of each one's aux word).
    pub fn fresh_bits(&self, key: u32, aux: &mut [u32]) {
        let Some(fresh) = &self.show.fresh else {
            return;
        };
        if crate::session::split_key(key).0 != fresh.scene {
            return;
        }
        let Some(held) = self.node(key) else {
            return;
        };
        for (a, i) in aux.iter_mut().zip(&held.points.index) {
            if fresh.holds(*i) {
                *a |= points::FRESH_BIT;
            }
        }
    }

    /// Draw the next frames without effects (a picture is being taken), or with them again.
    pub fn show_clean(&mut self, on: bool) {
        self.show.clean = on;
    }

    // --- the page's pointers and caption ----------------------------------------------------

    /// Each frame's numbers: how many pointers, then for each of four its
    /// shown (0 or 1), x, y (canvas pixels), opacity, clicks, and two spare;
    /// then the caption's opacity, its progress (-1 for none) and whether
    /// following is paused (0 or 1).
    pub fn show_hud(&self) -> Vec<f32> {
        let mut out = vec![0.0; HUD_LEN];
        if !self.show_live() || self.scenes().next().is_none() {
            return out;
        }
        let now = self.clock_ms;
        let fade = |last: f64| (1.0 - ((now - last - LINGER_MS) / FADE_MS).clamp(0.0, 1.0)) as f32;
        let rect = crate::views::rects(self.layout.count, self.canvas.0, self.canvas.1).first().copied().unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let aspect = rect[2] / rect[3].max(1.0);
        out[0] = self.show.cursors.len() as f32;
        for (i, c) in self.show.cursors.iter().enumerate().take(MOST_CURSORS) {
            let busy = self.show.effects.iter().any(|e| e.cursor == i && e.end() > now);
            let alpha = if busy { 1.0 } else { fade(c.last) };
            let place = c.pos.and_then(|p| self.camera.project(self.to_local(p.to_array()), aspect)).filter(|(u, v)| (0.0..=1.0).contains(u) && (0.0..=1.0).contains(v));
            let at = 1 + i * 7;
            if let (Some((u, v)), true) = (place, alpha > 0.0) {
                out[at] = 1.0;
                out[at + 1] = rect[0] + u * rect[2];
                out[at + 2] = rect[1] + v * rect[3];
                out[at + 3] = alpha;
            }
            out[at + 4] = c.clicks as f32;
        }
        let cap = &self.show.caption;
        let at = 1 + MOST_CURSORS * 7;
        let running = cap.job.is_some_and(|j| self.analyses.running.contains_key(&j));
        if cap.cursor.is_some() && !cap.text.is_empty() {
            out[at] = if running { 1.0 } else { fade(cap.at) };
        }
        out[at + 1] = match cap.job.filter(|_| running) {
            Some(j) => self.analyses.progress.get(&j).copied().unwrap_or(0.0).clamp(0.0, 1.0),
            None => -1.0,
        };
        out[at + 2] = f32::from(u8::from(self.show.paused && self.agents.settings.follow));
        out
    }

    /// The words and colours the page shows: each pointer's name and colour,
    /// and the caption.
    pub fn show_text(&self) -> String {
        let cursors: Vec<Value> = self.show.cursors.iter().map(|c| json!({ "name": c.shown, "rgb": hex(c.rgb) })).collect();
        let cap = &self.show.caption;
        let caption = cap.cursor.and_then(|i| self.show.cursors.get(i)).map(|c| json!({ "name": c.shown, "rgb": hex(c.rgb), "text": cap.text }));
        json!({ "cursors": cursors, "caption": caption, "follow": self.agents.settings.follow, "watch": self.agents.settings.watch }).to_string()
    }

    /// Changes when `show_text` would.
    pub fn show_rev(&self) -> u32 {
        self.show.rev
    }

    /// What the show holds now, for tests and the console.
    pub fn show_state(&self) -> String {
        let fx = self.point_fx();
        json!({
            "effects": self.show.effects.len(),
            "point": fx.on.then(|| json!({ "target": fx.target, "front": fx.front, "width": fx.width, "fade": fx.fade, "ahead": fx.ahead })),
            "fresh": self.show.fresh.as_ref().map_or(0, |f| f.len()),
            "fresh_rev": self.show.fresh_rev,
            "rise": self.surface_rise(),
            "paused": self.show.paused,
            "following": self.show.following,
            "cursors": self.show.cursors.len(),
        })
        .to_string()
    }

    /// An agent clicked: its pointer goes there and ripples.
    pub(crate) fn show_click(&mut self, agent: &str, x: f32, y: f32, view: usize) {
        if !self.show_live() {
            return;
        }
        let i = self.cursor_of(agent);
        let world = crate::pick::pick(self, view, x, y, crate::pick::RADIUS_PX).map(|h| DVec3::from(h.world)).or_else(|| {
            let port = self.viewports().get(view)?;
            let r = port.rect;
            let local = port.camera.focus_point((x - r[0]) / r[2].max(1.0), (y - r[1]) / r[3].max(1.0), r[2] / r[3].max(1.0));
            let o = self.origin();
            Some(DVec3::new(f64::from(local.x) + o[0], f64::from(local.y) + o[1], f64::from(local.z) + o[2]))
        });
        let c = &mut self.show.cursors[i];
        if let Some(w) = world {
            c.target = Some(w);
            // A click is where the pointer is: no slide to it after.
            if c.pos.is_none() {
                c.pos = Some(w);
            }
        }
        c.clicks = c.clicks.wrapping_add(1);
        c.last = self.clock_ms;
    }

    // --- commands --------------------------------------------------------------------------

    pub(crate) fn show_command(&mut self, id: &str, args: &Value) -> Option<Result<(), String>> {
        let flip = |on: bool| args.get("on").and_then(Value::as_bool).unwrap_or(!on);
        let result = match id {
            "agents.watch" => {
                let on = flip(self.agents.settings.watch);
                self.agents.settings.watch = on;
                if !on {
                    self.show_reset();
                }
                // The page shows or hides its pointers and caption with it.
                self.show.rev = self.show.rev.wrapping_add(1);
                self.say(if on { "Agents' work is shown as it happens." } else { "Agents' work is no longer shown as it happens." });
                Ok(())
            }
            "agents.follow" => {
                let on = flip(self.agents.settings.follow);
                self.agents.settings.follow = on;
                self.show.paused = false;
                self.show.quiet_until = 0.0;
                self.show.rev = self.show.rev.wrapping_add(1);
                self.say(if on { "The view follows agents' work." } else { "The view stays where you put it." });
                Ok(())
            }
            "agents.locate" => (|| {
                let n = args.get("step").and_then(Value::as_u64).ok_or("This needs the \"step\" to show.")?;
                let row = self.agents.steps.iter().find(|r| r.id == n).ok_or("That step is no longer listed.")?;
                let [lo, hi] = row.focus.ok_or("That step changed nothing that can be shown.")?;
                let (lo, hi) = (DVec3::from(lo), DVec3::from(hi));
                let ids = row.objects.clone();
                let agent = row.agent.clone();
                // Going there is the user's own move: following waits for them.
                self.show_user_view();
                let (a, b) = (self.to_local(lo.to_array()), self.to_local(hi.to_array()));
                let r = ((b - a).length() * 0.5).max(0.5) * 1.2;
                let mut to = self.camera_goal();
                to.fit(a - Vec3::splat(r), b + Vec3::splat(r));
                self.go(to);
                let cursor = self.cursor_of(&agent);
                let start = self.clock_ms + if self.motion { 260.0 } else { 0.0 };
                let mut pulses: Vec<Effect> = ids.iter().filter_map(|id| self.drawing.objects.get(id)).map(|o| Effect::pulse(&self.shape_now(o), self.object_colours(o).0, cursor)).collect();
                if pulses.is_empty() {
                    pulses.push(Effect::pulse(&Shape::Cuboid { center: ((lo + hi) * 0.5).to_array(), size: (hi - lo).max(DVec3::splat(0.2)).to_array(), yaw: 0.0 }, [255, 255, 255, 255], cursor));
                }
                for mut e in pulses {
                    e.start = start;
                    e.pulse_ms *= 1.6;
                    self.show.effects.push(e);
                }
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

#[cfg(test)]
mod tests;

#[cfg(test)]
mod small {
    use super::*;

    #[test]
    fn names_read_well() {
        assert_eq!(shown_name("claude-code"), "Claude Code");
        assert_eq!(shown_name("Claude Code"), "Claude Code");
        assert_eq!(shown_name("journey"), "journey");
        assert_eq!(shown_name("my_agent"), "My Agent");
    }

    #[test]
    fn smooth_runs_from_naught_to_one() {
        assert_eq!(smooth(-1.0), 0.0);
        assert_eq!(smooth(0.5), 0.5);
        assert_eq!(smooth(2.0), 1.0);
    }

    #[test]
    fn boxes_join() {
        let a = Some((DVec3::ZERO, DVec3::ONE));
        let b = Some((DVec3::splat(-1.0), DVec3::splat(0.5)));
        assert_eq!(join(a, b), Some((DVec3::splat(-1.0), DVec3::ONE)));
        assert_eq!(join(None, b), b);
        assert_eq!(bounds([DVec3::ONE, DVec3::ZERO, DVec3::splat(f64::NAN)]), Some((DVec3::ZERO, DVec3::ONE)));
    }
}
