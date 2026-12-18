//! The state of one open workspace: its scenes, the camera, and which nodes
//! are held in memory. Nothing here touches the browser or the GPU; the
//! caller asks what to fetch, hands back what arrived, and is told what to
//! upload, evict and draw.

use crate::camera::{Camera, Preset};
use crate::clip::Clip;
use crate::cloud::{Attrs, Points};
use crate::color::{self, Mode, Paint};
use crate::keymap::Keymap;
use crate::layout::Dock;
use crate::measure::{Kind, Measure, Units};
use crate::nav::{Drag, Glide, Style};
use crate::octree::{self, LodView, Octree, NONE};
use crate::ramp::{self, Ramp};
use crate::settings::Settings;
use crate::ui::{Job, Palette, TOPICS};
use crate::views::{self, Layout, ViewKind, Viewport};
use glam::Vec3;
use std::collections::{HashMap, HashSet};

/// Nodes that may be on their way from storage at once.
pub const MAX_IN_FLIGHT: usize = 8;
/// Points drawn per frame unless the user changes it. Measured on an Intel
/// UHD 620: two million points hold 60 frames per second.
pub const DEFAULT_BUDGET: u64 = 2_000_000;
/// Memory for node data kept on the CPU side.
pub const DEFAULT_CPU_LIMIT: usize = 256 << 20;
/// Scenes that can be open together. Keys keep 8 bits for the scene and the
/// last slot is the renderer's own.
pub const MAX_SCENES: usize = 255;

/// One number for a node of a scene, used as the renderer's key.
pub fn key_of(scene: u32, node: u32) -> u32 {
    scene << 24 | node & 0x00FF_FFFF
}

pub fn split_key(key: u32) -> (u32, u32) {
    (key >> 24, key & 0x00FF_FFFF)
}

struct Loaded {
    points: Points,
    bytes: usize,
    /// The last frame this node was drawn in.
    last_used: u64,
}

pub struct Scene {
    pub name: String,
    pub tree: Octree,
    /// Where this scene sits relative to the session's origin.
    pub shift: [f32; 3],
    loaded: HashMap<u32, Loaded>,
    /// Asked for, not yet arrived.
    pending: HashSet<u32>,
    selected: Vec<u32>,
    /// Given when the scene opens and again when it moves: work begun on it
    /// before then no longer fits it (its slot may hold another file since).
    pub(crate) stamp: u64,
    /// The size of the file it was read from, in bytes, when known: with its
    /// name, how a file already open is told.
    pub(crate) bytes: u64,
}

/// A cloud this far from the ones open is better off in a tab of its own:
/// positions are kept as 32-bit numbers from one shared zero.
pub const FAR_M: f32 = 50_000.0;

/// A loaded node as the renderer needs it.
pub struct NodeView<'a> {
    pub points: &'a Points,
    /// The node's corner, in its scene's coordinates.
    pub base: [f32; 3],
    pub shift: [f32; 3],
    pub bytes: usize,
}

pub struct Session {
    pub camera: Camera,
    /// Points to draw per frame at most.
    pub budget: u64,
    /// Nodes smaller than this on screen are not drawn.
    pub min_px: f32,
    /// Point size in device pixels.
    pub(crate) point_px: f32,
    pub(crate) round_points: bool,
    pub(crate) keymap: Keymap,
    pub(crate) palette: Palette,
    pub(crate) jobs: Vec<Job>,
    pub(crate) next_job: u32,
    /// One revision per topic in `ui::TOPICS`.
    pub(crate) revs: [u32; TOPICS.len()],
    /// The latest thing to tell the user.
    pub(crate) message: String,
    /// What the status topic last showed, to notice when it moves.
    shown: (u64, usize, usize),
    /// How points are coloured.
    pub(crate) mode: Mode,
    /// The mode follows what the open clouds carry until the user picks one.
    pub(crate) mode_auto: bool,
    pub(crate) ramp: String,
    /// Ramps the user made.
    pub(crate) ramps: Vec<Ramp>,
    /// A range set by hand for a mode, in the mode's own units.
    pub(crate) range_manual: Option<(Mode, [f64; 2])>,
    pub(crate) single: [u8; 3],
    pub(crate) edl: f32,
    /// The strength to go back to when depth shading is switched on again.
    pub(crate) edl_last: f32,
    pub(crate) adaptive: bool,
    pub(crate) theme: String,
    /// The measuring tool in hand, if any.
    pub(crate) tool: Option<Kind>,
    /// The points placed so far for the measurement being made, in world coordinates.
    pub(crate) draft: Vec<[f64; 3]>,
    /// The cloud point under the pointer while a tool is in hand.
    pub(crate) hover: Option<[f64; 3]>,
    pub(crate) measures: Vec<Measure>,
    pub(crate) next_measure: u64,
    pub(crate) units: Units,
    pub(crate) clips: Vec<Clip>,
    /// Points classed as noise (7, 18) are not drawn.
    pub(crate) hide_noise: bool,
    pub(crate) next_clip: u64,
    /// Where the panels sit, and layouts saved by name.
    pub(crate) dock: Dock,
    pub(crate) docks: std::collections::BTreeMap<String, Dock>,
    /// What the export controls are set to.
    pub(crate) export_scene: u32,
    pub(crate) export_format: String,
    /// Bumped by changes that only the panels show.
    pub(crate) panels_rev: u32,
    /// A colour ramp being edited; the cloud shows it while it is.
    pub(crate) ramp_draft: Option<Ramp>,
    /// What the Keys panel is narrowed to, and the command waiting for a key.
    pub(crate) keys_filter: String,
    pub(crate) capturing: Option<&'static str>,
    /// Files with more points than this are indexed in parts.
    pub(crate) large_above: u64,
    /// A recording shown frame by frame.
    pub(crate) recording: Option<crate::frames::Recording>,
    /// How the canvas is split.
    pub(crate) layout: Layout,
    /// Canvas size in pixels.
    pub(crate) canvas: (f32, f32),
    /// The views as drawn in the latest frame.
    pub(crate) ports: Vec<Viewport>,
    pub(crate) style: Style,
    pub(crate) drag: Option<Drag>,
    pub(crate) glide: Option<Glide>,
    /// Glide between views instead of jumping.
    pub(crate) motion: bool,
    pub(crate) grid: bool,
    pub(crate) cube_hover: Option<Preset>,
    /// What the view topic last showed of the main camera.
    pub(crate) shown_view: (Option<Preset>, bool),
    /// World position of the session's own zero; the first scene sets it.
    origin: Option<[f64; 3]>,
    scenes: Vec<Option<Scene>>,
    cpu_limit: usize,
    cpu_bytes: usize,
    frame: u64,
    draw: Vec<u32>,
    drawn_points: u64,
    /// In view, not loaded, not on their way; most important first.
    candidates: Vec<(u32, u32)>,
    /// Milliseconds the session has run, from `advance`.
    pub(crate) clock_ms: f64,
    /// Parts that could not be read: how often, and when to try again.
    failed: HashMap<u32, (u32, f64)>,
    /// Scenes a failed part has been reported for.
    failed_said: HashSet<u32>,
    /// Scenes closed since the page last asked, so it can let their readers go.
    closed: Vec<u32>,
    /// Text files to read again with chosen columns.
    pub(crate) rereads: Vec<(u32, Vec<String>)>,
    /// Drawn objects, their history, and the drawing tool in hand.
    pub(crate) drawing: crate::draw::Drawing,
    /// The label list and the label each kind of drawing gets.
    pub(crate) labels: crate::annotate::Labels,
    /// The hat, the tasks, review comments and the permanent log.
    pub(crate) work: crate::workflow::Work,
    /// Analyses waiting, running and done.
    pub(crate) analyses: crate::analysis::session::Analyses,
    /// Control points for georeferencing.
    pub(crate) georef: crate::analysis::georef::Controls,
    /// The project's coordinate system and its clouds' files'.
    pub(crate) crs: crate::crs::session::CrsState,
    /// The Survey panel's choices and settings.
    pub(crate) survey: crate::analysis::panels::Survey,
    /// Agents: what the user allows, Stop, who is connected, their steps.
    pub(crate) agents: crate::agent::Agents,
    /// Agents' work shown as it happens: effects, pointers, the caption.
    pub(crate) show: crate::show::Show,
    /// Tab commands run here (by a key, or the command list) for the workspace to carry out.
    pub(crate) tab_requests: Vec<(String, serde_json::Value)>,
    /// A recording's frame is being opened as a cloud: the view is the player's.
    pub(crate) opening_frame: bool,
    /// The other projects open, by tab id and name (the workspace keeps it), for taking up their labels.
    pub(crate) other_tabs: Vec<(u32, String)>,
    uploads: Vec<u32>,
    evictions: Vec<u32>,
    /// The last scene stamp given.
    stamped: u64,
}

impl Default for Session {
    fn default() -> Session {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Session {
        let defaults = Settings::default();
        Session {
            camera: Camera::default(),
            budget: defaults.budget,
            min_px: defaults.min_px,
            point_px: defaults.point_px,
            round_points: defaults.round_points,
            keymap: defaults.keymap,
            palette: Palette::default(),
            jobs: Vec::new(),
            next_job: 0,
            revs: [1; TOPICS.len()],
            message: String::new(),
            shown: (0, 0, 0),
            mode: Mode::Height,
            mode_auto: true,
            ramp: defaults.ramp.clone(),
            ramps: Vec::new(),
            range_manual: None,
            single: defaults.single,
            edl: defaults.edl,
            edl_last: defaults.edl,
            adaptive: defaults.adaptive,
            theme: defaults.theme.clone(),
            tool: None,
            draft: Vec::new(),
            hover: None,
            measures: Vec::new(),
            next_measure: 0,
            units: defaults.units,
            clips: Vec::new(),
            hide_noise: false,
            next_clip: 0,
            dock: Dock::default(),
            docks: std::collections::BTreeMap::new(),
            export_scene: 0,
            export_format: "las".to_string(),
            panels_rev: 0,
            ramp_draft: None,
            keys_filter: String::new(),
            capturing: None,
            large_above: crate::octree::OUT_OF_CORE_ABOVE,
            recording: None,
            layout: Layout::default(),
            canvas: (1.0, 1.0),
            ports: Vec::new(),
            style: Style::Orbit,
            drag: None,
            glide: None,
            motion: true,
            grid: true,
            cube_hover: None,
            shown_view: (None, false),
            origin: None,
            scenes: Vec::new(),
            cpu_limit: DEFAULT_CPU_LIMIT,
            cpu_bytes: 0,
            frame: 0,
            draw: Vec::new(),
            drawn_points: 0,
            candidates: Vec::new(),
            clock_ms: 0.0,
            failed: HashMap::new(),
            failed_said: HashSet::new(),
            closed: Vec::new(),
            rereads: Vec::new(),
            drawing: crate::draw::Drawing::default(),
            labels: crate::annotate::Labels::default(),
            work: crate::workflow::Work::default(),
            analyses: crate::analysis::session::Analyses::default(),
            georef: crate::analysis::georef::Controls::default(),
            crs: crate::crs::session::CrsState::default(),
            survey: crate::analysis::panels::Survey::default(),
            agents: crate::agent::Agents { settings: defaults.agents.clone(), ..Default::default() },
            show: crate::show::Show::default(),
            tab_requests: Vec::new(),
            opening_frame: false,
            other_tabs: Vec::new(),
            uploads: Vec::new(),
            evictions: Vec::new(),
            stamped: 0,
        }
    }

    // --- scenes -------------------------------------------------------------

    /// Add a scene. Returns its id, or `u32::MAX` when no more can be opened.
    pub fn scene_open(&mut self, name: &str, tree: Octree) -> u32 {
        let slot = match self.scenes.iter().position(Option::is_none) {
            Some(slot) => slot,
            None if self.scenes.len() < MAX_SCENES => {
                self.scenes.push(None);
                self.scenes.len() - 1
            }
            None => return u32::MAX,
        };
        let first = self.scenes.iter().all(Option::is_none);
        let others = self.scene_bounds();
        let origin = *self.origin.get_or_insert(tree.origin);
        let shift = [0, 1, 2].map(|k| (tree.origin[k] - origin[k]) as f32);
        let (lo, hi) = (Vec3::from(tree.min) + Vec3::from(shift), Vec3::from(tree.max) + Vec3::from(shift));
        let holds_points = !tree.nodes.is_empty();
        if first && holds_points {
            self.camera.fit(lo, hi);
        }
        self.stamped += 1;
        self.scenes[slot] = Some(Scene { name: name.to_string(), tree, shift, loaded: HashMap::new(), pending: HashSet::new(), selected: Vec::new(), stamp: self.stamped, bytes: 0 });
        if !first && holds_points && !self.opening_frame {
            self.scene_arrived(name, lo, hi, others);
        }
        // A new cloud in the slot is nobody's until the page says an agent opened it.
        self.agents.opened.remove(&(slot as u32));
        self.pick_mode();
        self.touch_all(&["scene", "look"]);
        // A conversion to the project's system goes first: grids made again wait for it.
        self.crs_cloud_opened(slot as u32);
        self.analysis_cloud_opened(slot as u32);
        slot as u32
    }

    /// A cloud opened beside others: it is brought into view when the view
    /// does not show it (with the others when they are near, alone when far),
    /// and one very far from the others is said to be.
    fn scene_arrived(&mut self, name: &str, lo: Vec3, hi: Vec3, others: Option<([f32; 3], [f32; 3])>) {
        if !(lo.is_finite() && hi.is_finite()) {
            return;
        }
        let mut frame = (lo, hi);
        if let Some((a, b)) = others {
            let (a, b) = (Vec3::from(a), Vec3::from(b));
            let apart = ((lo + hi) * 0.5 - (a + b) * 0.5).length();
            if apart > FAR_M {
                self.say(&format!("{name} is {:.0} km from what is open here. In a project of its own (the + beside the tabs) it keeps its full precision.", apart / 1000.0));
            }
            let (all_lo, all_hi) = (lo.min(a), hi.max(b));
            if (all_hi - all_lo).length() <= 4.0 * (hi - lo).length().max((b - a).length()) {
                frame = (all_lo, all_hi);
            }
        }
        let o = glam::DVec3::from(self.origin());
        if self.follow_goal(o + lo.as_dvec3(), o + hi.as_dvec3()).is_some() {
            let mut to = self.camera.clone();
            to.fit(frame.0, frame.1);
            self.go_itself(to);
        }
    }

    /// Say how large the file a cloud was read from is.
    pub(crate) fn scene_bytes_set(&mut self, id: u32, bytes: u64) {
        if let Some(Some(s)) = self.scenes.get_mut(id as usize) {
            s.bytes = bytes;
        }
    }

    /// Bring one cloud into view.
    pub(crate) fn scene_frame(&mut self, id: u32) {
        let Some(s) = self.scene(id).filter(|s| !s.tree.nodes.is_empty()) else {
            return;
        };
        let (lo, hi) = (Vec3::from(s.tree.min) + Vec3::from(s.shift), Vec3::from(s.tree.max) + Vec3::from(s.shift));
        let mut to = self.camera.clone();
        to.fit(lo, hi);
        self.go_itself(to);
    }

    pub fn scene_close(&mut self, id: u32) {
        let Some(scene) = self.scenes.get_mut(id as usize).and_then(Option::take) else {
            return;
        };
        self.agents.opened.remove(&id);
        for (node, loaded) in scene.loaded {
            self.cpu_bytes = self.cpu_bytes.saturating_sub(loaded.bytes);
            self.evictions.push(key_of(id, node));
        }
        self.uploads.retain(|&key| split_key(key).0 != id);
        self.failed.retain(|&key, _| split_key(key).0 != id);
        self.failed_said.remove(&id);
        self.closed.push(id);
        self.crs_cloud_closed(id);
        self.analysis_cloud_closed(id);
        // A file's card goes with its scene.
        let before = self.jobs.len();
        self.jobs.retain(|job| job.scene != Some(id));
        if self.jobs.len() != before {
            self.touch("jobs");
        }
        if self.scenes.iter().all(Option::is_none) {
            self.origin = None;
        }
        self.pick_mode();
        self.touch_all(&["scene", "look"]);
    }

    /// Scenes closed since the last call: their readers can be let go.
    pub fn take_closed(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.closed)
    }

    pub fn scene(&self, id: u32) -> Option<&Scene> {
        self.scenes.get(id as usize)?.as_ref()
    }

    /// A scene's stamp, while it is open.
    pub(crate) fn scene_stamp(&self, id: u32) -> Option<u64> {
        self.scene(id).map(|s| s.stamp)
    }

    /// Whether a scene has its parts here and none on the way (an empty
    /// scene counts as settled).
    pub(crate) fn scene_settled(&self, id: u32) -> bool {
        self.scenes.get(id as usize).and_then(Option::as_ref).is_some_and(|s| s.tree.nodes.is_empty() || (!s.loaded.is_empty() && s.pending.is_empty()))
    }

    pub fn scenes(&self) -> impl Iterator<Item = (u32, &Scene)> {
        self.scenes.iter().enumerate().filter_map(|(id, s)| Some((id as u32, s.as_ref()?)))
    }

    /// World position of the session's zero.
    pub fn origin(&self) -> [f64; 3] {
        self.origin.unwrap_or([0.0; 3])
    }

    /// The session's zero, when a cloud has set one.
    pub(crate) fn origin_set_already(&self) -> Option<[f64; 3]> {
        self.origin
    }

    /// Move the session's zero (the project went into another coordinate
    /// system): every cloud's parts are read again at their new shift.
    pub(crate) fn origin_set(&mut self, origin: [f64; 3]) {
        self.origin = Some(origin);
        let open: Vec<u32> = self.scenes().map(|(id, _)| id).collect();
        for scene in open {
            let nodes: Vec<u32> = self.scene(scene).map(|s| s.loaded.keys().copied().collect()).unwrap_or_default();
            self.drop_parts(scene, &nodes);
            if let Some(Some(s)) = self.scenes.get_mut(scene as usize) {
                s.shift = [0, 1, 2].map(|k| (s.tree.origin[k] - origin[k]) as f32);
                s.pending.clear();
            }
            self.show.touched.insert(scene);
        }
        self.touch_all(&["scene", "look"]);
    }

    /// Box around every open scene that has points, in session coordinates.
    pub fn scene_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut bounds: Option<([f32; 3], [f32; 3])> = None;
        for (_, scene) in self.scenes() {
            if scene.tree.nodes.is_empty() {
                continue;
            }
            let lo = [0, 1, 2].map(|k| scene.tree.min[k] + scene.shift[k]);
            let hi = [0, 1, 2].map(|k| scene.tree.max[k] + scene.shift[k]);
            bounds = Some(match bounds {
                None => (lo, hi),
                Some((min, max)) => ([0, 1, 2].map(|k| min[k].min(lo[k])), [0, 1, 2].map(|k| max[k].max(hi[k]))),
            });
        }
        bounds
    }

    // --- per frame ----------------------------------------------------------

    /// Work out what this frame draws and what is still missing. Call once
    /// per frame, before drawing. The canvas is `aspect` times `viewport_h`
    /// pixels wide and `viewport_h` tall.
    pub fn update(&mut self, aspect: f32, viewport_h: f32) {
        // What the user changed since the last frame is not shown.
        self.show_drop_user();
        self.recipe_tick();
        self.frame += 1;
        self.draw.clear();
        self.candidates.clear();
        self.drawn_points = 0;
        let h = if viewport_h.is_finite() && viewport_h > 0.0 { viewport_h } else { 1.0 };
        let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 1.0 };
        self.canvas = (aspect * h, h);

        let rects = views::rects(self.layout.count, self.canvas.0, self.canvas.1);
        let kinds = ViewKind::for_count(self.layout.count);
        // Each view gets an equal share of the points.
        let share = self.budget / rects.len().max(1) as u64;
        let mut ports = std::mem::take(&mut self.ports);
        ports.resize_with(rects.len(), || Viewport { kind: ViewKind::Main, rect: [0.0; 4], camera: Camera::default(), draw: Vec::new(), sizes: Vec::new() });
        let mut asked: HashSet<(u32, u32)> = HashSet::new();
        let mut shown: HashSet<u32> = HashSet::new();
        for (index, (rect, kind)) in rects.iter().zip(kinds).enumerate() {
            let camera = self.layout.camera(&self.camera, index);
            let port = &mut ports[index];
            port.kind = *kind;
            port.rect = *rect;
            port.draw.clear();
            port.sizes.clear();
            // One budget for all scenes in this view, shared by how prominent
            // their parts are, so a scene opened later is not starved.
            let views: Vec<Option<LodView>> = self
                .scenes
                .iter()
                .map(|slot| {
                    slot.as_ref().map(|scene| {
                        // The camera as this scene's own coordinates see it.
                        let mut local = camera.clone();
                        local.target -= Vec3::from(scene.shift);
                        LodView::new(&local, rect[2] / rect[3].max(1.0), rect[3])
                    })
                })
                .collect();
            let present: Vec<usize> = (0..self.scenes.len()).filter(|&id| self.scenes[id].is_some() && views[id].is_some()).collect();
            let mut picked: Vec<Vec<u32>> = present.iter().map(|&id| self.scenes[id].as_mut().map(|s| std::mem::take(&mut s.selected)).unwrap_or_default()).collect();
            {
                let pairs: Vec<(&Octree, &LodView)> = present.iter().filter_map(|&id| Some((&self.scenes[id].as_ref()?.tree, views[id].as_ref()?))).collect();
                octree::select_many(&pairs, share, self.min_px, &mut picked);
            }
            for (&id, list) in present.iter().zip(picked) {
                if let Some(scene) = self.scenes[id].as_mut() {
                    scene.selected = list;
                }
            }
            for (id, slot) in self.scenes.iter_mut().enumerate() {
                let Some(scene) = slot else {
                    continue;
                };
                let first = port.draw.len();
                for &node in &scene.selected {
                    let count = u64::from(scene.tree.nodes[node as usize].count);
                    match scene.loaded.get_mut(&node) {
                        Some(loaded) => {
                            loaded.last_used = self.frame;
                            let key = key_of(id as u32, node);
                            port.draw.push(key);
                            // A node shown in several views is still the same points.
                            if shown.insert(key) {
                                self.drawn_points += count;
                            }
                        }
                        None if !scene.pending.contains(&node) => {
                            // A part that failed waits before it is asked for again.
                            let waiting = self.failed.get(&key_of(id as u32, node)).is_some_and(|f| f.1 > self.clock_ms);
                            if !waiting && asked.insert((id as u32, node)) {
                                self.candidates.push((id as u32, node));
                            }
                        }
                        None => {}
                    }
                }
                // A node with nothing finer drawn over it is the coarsest the
                // view has there: its points grow to close the gaps between
                // them. Points with finer ones on top stay small.
                let on_screen: HashSet<u32> = port.draw[first..].iter().map(|&key| split_key(key).1).collect();
                for &key in &port.draw[first..] {
                    let node = &scene.tree.nodes[split_key(key).1 as usize];
                    let coarsest = node.children.iter().all(|c| *c == NONE || !on_screen.contains(c));
                    let size = if self.adaptive && coarsest { scene.tree.spacing / (1u32 << node.level.min(30)) as f32 } else { 0.0 };
                    port.sizes.push(size);
                }
            }
            port.camera = camera;
        }
        if let Some(main) = ports.first() {
            self.draw.extend_from_slice(&main.draw);
        }
        self.ports = ports;
        let now = (self.drawn_points, self.loading(), self.cpu_bytes >> 20);
        if now != self.shown {
            self.shown = now;
            self.touch("status");
        }
    }

    // --- settings -----------------------------------------------------------

    /// What should be remembered between visits.
    pub fn settings(&self) -> Settings {
        Settings {
            point_px: self.point_px,
            round_points: self.round_points,
            adaptive: self.adaptive,
            budget: self.budget,
            large_above: self.large_above,
            min_px: self.min_px,
            edl: self.edl,
            theme: self.theme.clone(),
            ramp: self.ramp.clone(),
            ramps: self.ramps.clone(),
            single: self.single,
            units: self.units,
            dock: self.dock.clone(),
            docks: self.docks.clone(),
            keymap: self.keymap.clone(),
            draw: self.drawing.settings,
            person: self.work.person.clone(),
            agents: self.agents.settings.clone(),
        }
    }

    pub fn apply_settings(&mut self, settings: Settings) {
        let settings = settings.sanitized();
        self.point_px = settings.point_px;
        self.round_points = settings.round_points;
        self.budget = settings.budget;
        self.large_above = settings.large_above;
        self.min_px = settings.min_px;
        self.keymap = settings.keymap;
        self.adaptive = settings.adaptive;
        self.edl = settings.edl;
        if settings.edl > 0.0 {
            self.edl_last = settings.edl;
        }
        self.theme = settings.theme;
        self.ramp = settings.ramp;
        self.ramps = settings.ramps;
        self.single = settings.single;
        self.units = settings.units;
        self.dock = settings.dock;
        self.docks = settings.docks;
        self.drawing.settings = settings.draw;
        self.work.person = settings.person;
        self.agents.settings = settings.agents;
        self.touch_all(&["commands", "view", "settings", "look", "measure", "layout", "draw", "agents"]);
        if self.palette.open {
            self.touch("palette");
        }
    }

    pub fn point_px(&self) -> f32 {
        self.point_px
    }

    pub fn round_points(&self) -> bool {
        self.round_points
    }

    // --- colour ---------------------------------------------------------------

    pub fn color_mode(&self) -> Mode {
        self.mode
    }

    /// Whether any open cloud carries what a mode needs.
    pub fn mode_available(&self, mode: Mode) -> bool {
        if mode == Mode::Deviation {
            return self.deviation_shown().is_some();
        }
        if mode == Mode::Change {
            return self.change_shown().is_some();
        }
        match mode.needs() {
            None => true,
            Some(attr) => self.scenes().any(|(_, s)| s.tree.attrs.contains(attr)),
        }
    }

    /// Choose the mode that suits the open clouds, unless the user has
    /// chosen one that still works.
    pub(crate) fn pick_mode(&mut self) {
        if !self.mode_auto && self.mode_available(self.mode) {
            return;
        }
        let has = |attr: Attrs| self.scenes().any(|(_, s)| s.tree.attrs.contains(attr));
        self.mode = if has(Attrs::RGB) {
            Mode::Rgb
        } else if has(Attrs::INTENSITY) {
            Mode::Intensity
        } else {
            Mode::Height
        };
        self.mode_auto = true;
    }

    pub(crate) fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.mode_auto = false;
        self.touch("look");
    }

    /// The range a mode's colours are spread over when the user has not set
    /// one, in the mode's own units. Heights are real heights.
    pub(crate) fn auto_range(&self, mode: Mode) -> [f64; 2] {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        match mode {
            Mode::Height => {
                let base = self.origin()[2];
                for (_, scene) in self.scenes().filter(|(_, s)| !s.tree.nodes.is_empty()) {
                    let [a, b] = scene.tree.spread.z;
                    lo = lo.min(base + f64::from(a + scene.shift[2]));
                    hi = hi.max(base + f64::from(b + scene.shift[2]));
                }
            }
            Mode::Intensity => {
                for (_, scene) in self.scenes().filter(|(_, s)| s.tree.attrs.contains(Attrs::INTENSITY)) {
                    let [a, b] = scene.tree.spread.intensity;
                    lo = lo.min(f64::from(a));
                    hi = hi.max(f64::from(b));
                }
            }
            Mode::Return => return [1.0, 5.0],
            Mode::Distance => {
                let (dist, span) = (f64::from(self.camera.dist), f64::from(self.camera.span));
                return [(dist - span).max(0.0), dist + span];
            }
            Mode::Rgb | Mode::Class | Mode::Single | Mode::Label | Mode::Deviation | Mode::Change => return [0.0, 1.0],
        }
        if lo.is_finite() && hi.is_finite() && hi > lo {
            [lo, hi]
        } else if lo.is_finite() {
            [lo - 0.5, lo + 0.5]
        } else {
            [0.0, 1.0]
        }
    }

    /// The range in use for the current mode, and whether it is automatic.
    pub(crate) fn color_range(&self) -> ([f64; 2], bool) {
        match self.range_manual {
            Some((mode, range)) if mode == self.mode => (range, false),
            _ => (self.auto_range(self.mode), true),
        }
    }

    /// Everything the renderer needs to colour points.
    pub fn paint(&self) -> Paint {
        let (range, _) = self.color_range();
        // Heights are stored relative to the session's zero.
        let base = if self.mode == Mode::Height { self.origin()[2] } else { 0.0 };
        let ramp = self.ramp_draft.as_ref().or_else(|| ramp::find(&self.ramp, &self.ramps)).or_else(|| ramp::find(ramp::DEFAULT, &[])).map(Ramp::lut).unwrap_or([[128, 128, 128, 255]; 256]);
        let background = if self.theme == "light" { [236.0 / 255.0, 238.0 / 255.0, 241.0 / 255.0] } else { [11.0 / 255.0, 13.0 / 255.0, 16.0 / 255.0] };
        Paint { mode: self.mode, range: [(range[0] - base) as f32, (range[1] - base) as f32], ramp, classes: color::class_colours(), single: self.single, edl: self.edl, background }
    }

    /// Files with more points than this are indexed in parts.
    pub fn large_above(&self) -> u64 {
        self.large_above
    }

    pub fn grid_on(&self) -> bool {
        self.grid
    }

    /// Height of the lowest point of any scene, where the ground grid lies.
    pub fn ground(&self) -> f32 {
        self.scene_bounds().map_or(0.0, |(min, _)| min[2])
    }

    /// The views of the latest frame, main view first.
    pub fn viewports(&self) -> &[Viewport] {
        &self.ports
    }

    /// Renderer keys the main view draws this frame, parents before children.
    pub fn draw_keys(&self) -> &[u32] {
        &self.draw
    }

    pub fn drawn_points(&self) -> u64 {
        self.drawn_points
    }

    // --- fetching nodes -----------------------------------------------------

    /// Nodes asked for and not yet answered.
    pub fn loading(&self) -> usize {
        self.scenes.iter().flatten().map(|s| s.pending.len()).sum()
    }

    /// `(scene, node)` pairs to fetch now, most important first. They count
    /// as on their way until `node_load` or `node_failed` answers each.
    /// A scene's points gained a kind of value (classes, colours).
    pub(crate) fn scene_attrs_add(&mut self, scene: u32, attrs: crate::cloud::Attrs) {
        if let Some(Some(s)) = self.scenes.get_mut(scene as usize) {
            s.tree.attrs.insert(attrs);
            self.touch_all(&["scene", "look"]);
        }
    }

    /// Parts of a scene whose points changed are dropped, so they are read again.
    /// Put a new index in place of a cloud's (the cloud was moved): every
    /// part is read again; the cloud keeps its name and its place in the list.
    pub(crate) fn scene_replace(&mut self, scene: u32, tree: Octree) -> Result<(), String> {
        let nodes: Vec<u32> = match self.scenes.get(scene as usize) {
            Some(Some(s)) => s.loaded.keys().copied().collect(),
            _ => return Err("the cloud is no longer open.".into()),
        };
        self.drop_parts(scene, &nodes);
        let origin = self.origin.unwrap_or(tree.origin);
        self.stamped += 1;
        let stamp = self.stamped;
        let Some(Some(s)) = self.scenes.get_mut(scene as usize) else {
            return Err("the cloud is no longer open.".into());
        };
        s.shift = [0, 1, 2].map(|k| (tree.origin[k] - origin[k]) as f32);
        s.tree = tree;
        s.stamp = stamp;
        s.pending.clear();
        s.selected.clear();
        self.candidates.retain(|(sc, _)| *sc != scene);
        // Alone, a cloud moved far keeps full precision: the view's origin
        // goes with it (a far shift in f32 would round to half a metre), and
        // the camera finds it again.
        if self.scenes().count() == 1 {
            if let Some(Some(s)) = self.scenes.get_mut(scene as usize) {
                self.origin = Some(s.tree.origin);
                s.shift = [0.0; 3];
                let (min, max) = (Vec3::from(s.tree.min), Vec3::from(s.tree.max));
                if !s.tree.nodes.is_empty() {
                    self.camera.fit(min, max);
                }
            }
        }
        self.failed.retain(|k, _| split_key(*k).0 != scene);
        self.show.touched.insert(scene);
        self.touch_all(&["scene", "look"]);
        Ok(())
    }

    pub(crate) fn drop_parts(&mut self, scene: u32, nodes: &[u32]) {
        let Some(Some(s)) = self.scenes.get_mut(scene as usize) else {
            return;
        };
        let mut freed = 0;
        let mut keys = Vec::new();
        for &node in nodes {
            if let Some(held) = s.loaded.remove(&node) {
                freed += held.bytes;
                keys.push(key_of(scene, node));
            }
        }
        self.cpu_bytes = self.cpu_bytes.saturating_sub(freed);
        for key in keys {
            self.uploads.retain(|&k| k != key);
            self.evictions.push(key);
        }
        // Its points changed: shown as a wave when an agent changed them.
        self.show.touched.insert(scene);
        self.touch("scene");
    }

    pub fn node_wanted(&mut self) -> Vec<(u32, u32)> {
        let room = MAX_IN_FLIGHT.saturating_sub(self.loading()).min(self.candidates.len());
        let wanted: Vec<(u32, u32)> = self.candidates.drain(..room).collect();
        for &(scene, node) in &wanted {
            if let Some(Some(s)) = self.scenes.get_mut(scene as usize) {
                s.pending.insert(node);
            }
        }
        wanted
    }

    /// A node's points arrived. Data that does not fit the tree is dropped.
    pub fn node_load(&mut self, scene: u32, node: u32, points: Points) {
        let Some(Some(s)) = self.scenes.get_mut(scene as usize) else {
            return;
        };
        s.pending.remove(&node);
        self.failed.remove(&key_of(scene, node));
        let Some(meta) = s.tree.nodes.get(node as usize) else {
            return;
        };
        if points.len() != meta.count as usize || points.index.len() != points.len() {
            return;
        }
        let bytes = points.bytes();
        if let Some(old) = s.loaded.insert(node, Loaded { points, bytes, last_used: self.frame }) {
            self.cpu_bytes = self.cpu_bytes.saturating_sub(old.bytes);
        }
        self.cpu_bytes += bytes;
        let key = key_of(scene, node);
        if !self.uploads.contains(&key) {
            self.uploads.push(key);
        }
        self.enforce_limit();
    }

    /// A node could not be fetched; it may be asked for again.
    pub fn node_failed(&mut self, scene: u32, node: u32) {
        let Some(Some(s)) = self.scenes.get_mut(scene as usize) else {
            return;
        };
        s.pending.remove(&node);
        let name = s.name.clone();
        // Try again after a second, then two, four, ... up to a minute.
        let entry = self.failed.entry(key_of(scene, node)).or_insert((0, 0.0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = self.clock_ms + (1000.0 * 2f64.powi(entry.0.min(16) as i32 - 1)).min(60_000.0);
        if self.failed_said.insert(scene) {
            self.say(&format!("Part of {name} could not be read. It will be tried again shortly."));
        }
    }

    pub fn node(&self, key: u32) -> Option<NodeView<'_>> {
        let (scene, node) = split_key(key);
        let s = self.scene(scene)?;
        let loaded = s.loaded.get(&node)?;
        Some(NodeView { points: &loaded.points, base: s.tree.nodes.get(node as usize)?.min, shift: s.shift, bytes: loaded.bytes })
    }

    /// Every node held in memory, for uploading again after the GPU context
    /// was lost.
    pub fn loaded_keys(&self) -> Vec<u32> {
        let mut keys: Vec<u32> = self.scenes().flat_map(|(id, s)| s.loaded.keys().map(move |&node| key_of(id, node))).collect();
        keys.sort_unstable();
        keys
    }

    /// Nodes that arrived since the last call and need uploading.
    pub fn take_uploads(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.uploads)
    }

    /// Nodes dropped from memory since the last call.
    pub fn take_evictions(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.evictions)
    }

    // --- memory -------------------------------------------------------------

    /// Give back every point held (the project is in a tab behind): its
    /// clouds stay open, and their parts are read again when they are drawn.
    pub(crate) fn sleep_points(&mut self) {
        for (id, slot) in self.scenes.iter_mut().enumerate() {
            let Some(scene) = slot else {
                continue;
            };
            for (node, _) in scene.loaded.drain() {
                self.evictions.push(key_of(id as u32, node));
            }
            scene.selected.clear();
        }
        self.uploads.clear();
        self.candidates.clear();
        self.cpu_bytes = 0;
    }

    pub fn cpu_bytes(&self) -> usize {
        self.cpu_bytes
    }

    pub fn set_cpu_limit(&mut self, bytes: usize) {
        self.cpu_limit = bytes;
        self.enforce_limit();
    }

    /// Drop nodes until memory fits: least recently drawn first, and never a
    /// node drawn in the current frame.
    fn enforce_limit(&mut self) {
        if self.cpu_bytes <= self.cpu_limit {
            return;
        }
        let mut idle: Vec<(u64, u32, u32, usize)> = Vec::new();
        for (id, scene) in self.scenes.iter().enumerate() {
            let Some(scene) = scene else {
                continue;
            };
            idle.extend(scene.loaded.iter().filter(|(_, l)| l.last_used < self.frame).map(|(&node, l)| (l.last_used, id as u32, node, l.bytes)));
        }
        idle.sort_unstable();
        for (_, scene, node, bytes) in idle {
            if self.cpu_bytes <= self.cpu_limit {
                break;
            }
            if let Some(Some(s)) = self.scenes.get_mut(scene as usize) {
                s.loaded.remove(&node);
            }
            self.cpu_bytes = self.cpu_bytes.saturating_sub(bytes);
            let key = key_of(scene, node);
            self.uploads.retain(|&k| k != key);
            self.evictions.push(key);
        }
    }
}
