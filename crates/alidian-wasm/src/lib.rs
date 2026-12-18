//! Browser bindings. The page talks to Rust only through `Engine` (the view)
//! and `Importer` (file reading, in a worker).

mod importer;
mod jsfile;
mod opfs;
mod sequencer;

use alidian_core::gizmo::{self, Overlay};
use alidian_core::nav::{Button, PointerEvent, PointerKind};
use alidian_core::scene;
use alidian_core::workspace::Workspace;
use alidian_core::settings::Settings;
use alidian_core::synth::{self, Tile};
use alidian_render::{DrawStats, FrameParams, Inset, Renderer, ViewDraw};
use glam::Vec3;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

pub use importer::Importer;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// How many frame intervals the frame-time median looks back over.
const INTERVALS: usize = 60;
/// Renderer keys for the benchmark cloud live in the slot no scene can have.
const BENCH_SCENE: u32 = 255;

#[wasm_bindgen]
pub struct Engine {
    canvas: HtmlCanvasElement,
    renderer: Renderer,
    /// The projects open, the one in front in `ws.session`.
    ws: Workspace,
    /// The project whose points are on the GPU.
    gpu_project: u32,
    lost: bool,
    width: u32,
    height: u32,

    last_time: f64,
    intervals: Vec<f32>,
    cursor: usize,
    drawn: DrawStats,

    bench: Vec<Tile>,
    bench_keys: Vec<u32>,
    spin: bool,
    /// The look revision the renderer's colour tables were made from.
    tables_rev: u32,
    /// What the surface uploaded last shows.
    surface_key: u64,
    /// The clip revision the uploaded nodes were filtered with, and whether
    /// any clip was being applied on the CPU then.
    clip_rev: u32,
    /// The painted labels' colours, and the points an agent just painted, as last uploaded.
    label_rev: u64,
    fresh_rev: u64,
    cpu_clipped: bool,
}

fn webgl2(canvas: &HtmlCanvasElement) -> Result<WebGl2RenderingContext, JsValue> {
    let opts = js_sys::Object::new();
    let set = |key: &str, value: JsValue| js_sys::Reflect::set(&opts, &JsValue::from_str(key), &value);
    set("antialias", JsValue::FALSE)?;
    set("alpha", JsValue::FALSE)?;
    set("depth", JsValue::TRUE)?;
    set("stencil", JsValue::FALSE)?;
    set("powerPreference", JsValue::from_str("high-performance"))?;
    canvas
        .get_context_with_context_options("webgl2", &opts)?
        .ok_or_else(|| JsValue::from_str("WebGL2 is not available in this browser"))?
        .dyn_into::<WebGl2RenderingContext>()
        .map_err(|_| JsValue::from_str("WebGL2 context has an unexpected type"))
}

fn median(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}

fn fail(message: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&message.to_string()).into()
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Result<Engine, JsValue> {
        let gl = glow::Context::from_webgl2_context(webgl2(&canvas)?);
        let renderer = Renderer::new(gl).map_err(fail)?;
        Ok(Engine {
            canvas,
            renderer,
            ws: Workspace::new(),
            gpu_project: 1,
            lost: false,
            width: 1,
            height: 1,
            last_time: 0.0,
            intervals: Vec::with_capacity(INTERVALS),
            cursor: 0,
            drawn: DrawStats::default(),
            bench: Vec::new(),
            bench_keys: Vec::new(),
            spin: false,
            tables_rev: 0,
            surface_key: 0,
            clip_rev: 0,
            label_rev: 0,
            fresh_rev: 0,
            cpu_clipped: false,
        })
    }

    pub fn version() -> String {
        alidian_core::VERSION.to_string()
    }

    /// Where a panel dragged over part of the layout would land: "left",
    /// "right", "top", "bottom", or "tab" for the target's own stack.
    pub fn dock_side(x: f32, y: f32, w: f32, h: f32, tabbable: bool) -> String {
        alidian_core::layout::drop_side(x, y, w, h, tabbable).name().to_string()
    }

    /// Match the drawing buffer to the canvas's CSS size and the device pixel ratio.
    pub fn resize(&mut self, css_w: f32, css_h: f32, dpr: f32) {
        let dpr = if dpr.is_finite() { dpr.clamp(0.5, 3.0) } else { 1.0 };
        let w = (css_w * dpr).round().max(1.0) as u32;
        let h = (css_h * dpr).round().max(1.0) as u32;
        if self.canvas.width() != w {
            self.canvas.set_width(w);
        }
        if self.canvas.height() != h {
            self.canvas.set_height(h);
        }
        self.width = w;
        self.height = h;
        self.renderer.resize(w, h);
        self.ws.session.resize(w as f32, h as f32);
    }

    /// Draw one frame with no effect of an agent's work in it, for a picture.
    pub fn frame_clean(&mut self, time_ms: f64) {
        self.ws.session.show_clean(true);
        self.frame(time_ms);
        self.ws.session.show_clean(false);
    }

    /// Each frame's numbers for the agents' pointers and the caption (see `Session::show_hud`).
    pub fn show_hud(&self) -> Vec<f32> {
        self.ws.session.show_hud()
    }

    /// The agents' names and colours, and what the caption says, as JSON.
    pub fn show_text(&self) -> String {
        self.ws.session.show_text()
    }

    /// Changes when `show_text` would.
    pub fn show_rev(&self) -> u32 {
        self.ws.session.show_rev()
    }

    /// What the show holds now, as JSON, for tests and the console.
    pub fn show_state(&self) -> String {
        self.ws.session.show_state()
    }

    /// Draw one frame. `time_ms` is the animation-frame timestamp.
    pub fn frame(&mut self, time_ms: f64) {
        if self.last_time > 0.0 && time_ms > self.last_time {
            let interval = (time_ms - self.last_time) as f32;
            self.ws.session.advance(interval);
            // The projects behind go on: their analyses end, agents work in them.
            self.ws.tick(interval, self.aspect(), self.height as f32);
            if self.intervals.len() < INTERVALS {
                self.intervals.push(interval);
            } else {
                self.intervals[self.cursor] = interval;
            }
            self.cursor = (self.cursor + 1) % INTERVALS;
        }
        self.last_time = time_ms;
        if self.lost {
            return;
        }
        if self.spin {
            self.ws.session.camera.orbit(0.01, 0.0);
        }
        self.drawn = self.draw();
    }

    fn aspect(&self) -> f32 {
        self.width as f32 / self.height.max(1) as f32
    }

    fn draw(&mut self) -> DrawStats {
        self.ws.session.update(self.aspect(), self.height as f32);
        self.gpu_follow();
        self.sync_gpu();
        let paint = self.ws.session.paint();
        let look = self.ws.session.revision("look");
        if look != self.tables_rev {
            self.renderer.set_tables(&paint.ramp, &paint.classes);
            self.tables_rev = look;
        }
        // A grid shown as a surface goes to the GPU once, when it changes.
        let surface = self.ws.session.surface_key();
        if surface != self.surface_key {
            self.surface_key = surface;
            match self.ws.session.surface_draw() {
                Some((mesh, base)) => self.renderer.set_surface(Some((&mesh.pos, &mesh.rgba, &mesh.index, base))),
                None => self.renderer.set_surface(None),
            }
        }
        // Painted labels and deviations are coloured as points go to the
        // GPU: when they change, or the mode does, the nodes go over again.
        // Points an agent just painted carry a bit the show's front looks for:
        // they go over again with the colours, once.
        let label_rev = self.ws.session.painted_rev();
        let fresh_rev = self.ws.session.fresh_rev();
        if label_rev != self.label_rev || fresh_rev != self.fresh_rev {
            self.label_rev = label_rev;
            self.fresh_rev = fresh_rev;
            for key in self.ws.session.loaded_keys() {
                self.upload_node(key);
            }
        }
        // Clips the shader cannot do are applied as points go to the GPU, so a
        // change to them means handing the nodes over again.
        let clip_rev = self.ws.session.revision("clip");
        if clip_rev != self.clip_rev {
            let now = self.ws.session.needs_cpu_clip();
            if now || self.cpu_clipped {
                for key in self.ws.session.loaded_keys() {
                    self.upload_node(key);
                }
            }
            self.cpu_clipped = now;
            self.clip_rev = clip_rev;
        }
        let session = &self.ws.session;
        let bench = !self.bench_keys.is_empty();
        let has_cloud = bench || session.scenes().next().is_some();
        let ground = if bench { -8.0 } else { session.ground() };

        // Build what goes over the points first, so the views can borrow it.
        let grids: Vec<Option<Overlay>> = session.viewports().iter().map(|port| (has_cloud && session.grid_on()).then(|| gizmo::grid(&port.camera, ground))).collect();
        // Nothing to find one's way around until a cloud is open, and nothing
        // of the project drawn over the empty view (see `view_overlay`).
        let overs: Vec<Overlay> = (0..session.viewports().len()).map(|index| session.view_overlay(index)).collect();
        let cube = session.cube_rect().filter(|_| has_cloud).map(|rect| (rect, gizmo::cube_camera(&session.camera), gizmo::view_cube(&session.camera, session.cube_hover())));
        let fx = if bench { Default::default() } else { session.point_fx() };
        let rise = session.surface_rise();

        let views: Vec<ViewDraw<'_>> = session
            .viewports()
            .iter()
            .enumerate()
            .map(|(index, port)| {
                let aspect = port.rect[2] / port.rect[3].max(1.0);
                let (near, far) = port.camera.clip_planes();
                ViewDraw {
                    rect: port.rect,
                    frame: FrameParams {
                        view_rot: port.camera.view_rot(),
                        proj: port.camera.proj(aspect),
                        eye: port.camera.eye(),
                        point_px: session.point_px(),
                        max_px: 28.0,
                        round: session.round_points(),
                        // A point grown to close gaps reaches a little past
                        // its neighbours.
                        px_per_unit: port.camera.px_per_unit(port.rect[3]) * 1.6,
                        mode: paint.mode.shader_id(),
                        range: paint.range,
                        single: paint.single.map(|c| f32::from(c) / 255.0),
                        near,
                        far,
                        ortho: port.camera.ortho,
                        clip: if bench { Default::default() } else { session.gpu_clips(port.camera.eye()) },
                        fx,
                    },
                    keys: if bench { &self.bench_keys } else { &port.draw },
                    sizes: if bench { &[] } else { &port.sizes },
                    under: grids[index].as_ref(),
                    over: overs.get(index).filter(|o| !o.tris.is_empty() || !o.lines.is_empty()),
                    surface: !bench,
                    rise,
                    inset: cube.as_ref().filter(|_| index == 0).map(|(rect, camera, overlay)| Inset { rect: *rect, view_rot: camera.view_rot(), proj: camera.proj(1.0), overlay }),
                }
            })
            .collect();
        self.renderer.draw_views(&views, paint.edl, paint.background)
    }

    /// Another project is drawn than the one whose points the GPU holds: its
    /// points, colours and surface go over instead.
    fn gpu_follow(&mut self) {
        let at = self.ws.at();
        if self.gpu_project == at {
            return;
        }
        self.gpu_project = at;
        self.renderer.evict_all();
        let _ = self.ws.session.take_evictions();
        let _ = self.ws.session.take_uploads();
        self.tables_rev = 0;
        self.surface_key = u64::MAX;
        self.label_rev = self.ws.session.painted_rev();
        self.fresh_rev = self.ws.session.fresh_rev();
        self.clip_rev = self.ws.session.revision("clip");
        self.cpu_clipped = self.ws.session.needs_cpu_clip();
        for key in self.ws.session.loaded_keys() {
            self.upload_node(key);
        }
    }

    /// Bring the GPU in step with what the session holds in memory.
    fn sync_gpu(&mut self) {
        for key in self.ws.session.take_evictions() {
            self.renderer.evict(key);
        }
        for key in self.ws.session.take_uploads() {
            self.upload_node(key);
        }
    }

    fn upload_node(&mut self, key: u32) {
        let Some(node) = self.ws.session.node(key) else {
            return;
        };
        let (mut pos, mut rgba, mut aux) = (node.points.pos.clone(), node.points.gpu_rgba(), node.points.gpu_aux());
        if let Some(painted) = self.ws.session.painted_rgba(key, &rgba) {
            rgba = painted;
        }
        self.ws.session.fresh_bits(key, &mut aux);
        if self.ws.session.needs_cpu_clip() {
            // Leave out the points that outlines and other CPU-side clips hide.
            if let Some(origin) = self.ws.session.scene(alidian_core::session::split_key(key).0).map(|s| s.tree.origin) {
                let class = &node.points.class;
                let keep: Vec<bool> = pos.iter().enumerate().map(|(i, p)| self.ws.session.cpu_point_shows([0, 1, 2].map(|k| origin[k] + f64::from(p[k])), class.get(i).copied().unwrap_or(0))).collect();
                let mut at = 0;
                pos.retain(|_| {
                    at += 1;
                    keep[at - 1]
                });
                at = 0;
                rgba.retain(|_| {
                    at += 1;
                    keep[at - 1]
                });
                at = 0;
                aux.retain(|_| {
                    at += 1;
                    keep[at - 1]
                });
            }
        }
        // A failed upload leaves the node undrawn; the next context restore
        // tries again.
        let _ = self.renderer.upload(key, node.base, node.shift, &pos, &rgba, &aux);
    }

    /// What the last frame drew, the median time between the last 60 frames,
    /// and what is held.
    pub fn stats(&self) -> String {
        let total: u64 = self.ws.session.scenes().map(|(_, s)| s.tree.total).sum();
        serde_json::json!({
            "points": self.drawn.points,
            "draws": self.drawn.draws,
            "frame_ms": median(&self.intervals),
            "loaded": self.renderer.points(),
            "lost": self.lost,
            "scenes": self.ws.session.scenes().count(),
            "total": total,
            "held_mb": self.ws.session.cpu_bytes() as f64 / f64::from(1 << 20),
        })
        .to_string()
    }

// --- pointer and wheel ----------------------------------------------------

    /// The pointer did something over the canvas. `kind` is 0 for down, 1 for
    /// move, 2 for up; `x`, `y` are canvas pixels from the top left;
    /// `button` and `buttons` are the browser's own numbers.
    pub fn pointer(&mut self, kind: u8, x: f32, y: f32, button: i32, buttons: u32, mods: u8) {
        let kind = match kind {
            0 => PointerKind::Down,
            1 => PointerKind::Move,
            _ => PointerKind::Up,
        };
        let button = if kind == PointerKind::Move {
            // A move does not say which button; take it from those held.
            match buttons {
                b if b & 1 != 0 => Button::Left,
                b if b & 2 != 0 => Button::Right,
                b if b & 4 != 0 => Button::Middle,
                _ => Button::None,
            }
        } else {
            match button {
                0 => Button::Left,
                1 => Button::Middle,
                2 => Button::Right,
                _ => Button::None,
            }
        };
        self.ws.user(|s| s.pointer(PointerEvent { kind, x, y, button, mods }));
    }

    /// The wheel turned. `delta_mode` is the browser's: 0 pixels, 1 lines,
    /// 2 pages.
    pub fn wheel(&mut self, x: f32, y: f32, delta_y: f32, delta_mode: u32, mods: u8) {
        let pixels = match delta_mode {
            1 => delta_y * 16.0,
            2 => delta_y * 800.0,
            _ => delta_y,
        };
        self.ws.user(|s| s.wheel(x, y, pixels, mods));
    }

    // --- commands, keys and panels -------------------------------------------

    /// Run a command by name with JSON arguments. Returns its result as JSON.
    pub fn run(&mut self, id: &str, args: &str) -> Result<String, JsValue> {
        let args = if args.trim().is_empty() { serde_json::Value::Null } else { serde_json::from_str(args).map_err(|_| fail("The command's arguments are not valid JSON."))? };
        match self.ws.run(id, &args) {
            Ok(value) => Ok(value.to_string()),
            Err(message) => {
                // Also put it where the user can see it.
                self.ws.session.say(&message);
                Err(fail(message))
            }
        }
    }

    /// A key went down. `mods` is Ctrl 1, Alt 2, Shift 4, Meta 8; `typing`
    /// says a text field has the focus. True when the key was used.
    pub fn key(&mut self, key: &str, code: &str, mods: u8, typing: bool) -> bool {
        self.ws.key(key, code, mods, typing)
    }

    /// The content of a panel topic as JSON.
    pub fn snapshot(&self, topic: &str) -> String {
        self.ws.snapshot(topic)
    }

    /// Changes whenever the topic's snapshot would.
    pub fn revision(&self, topic: &str) -> u32 {
        self.ws.revision(topic)
    }

    /// Where each label sits this frame: x, y in canvas pixels and 1 or 0 for
    /// shown or hidden, three numbers per label, in the order of `label_texts`.
    pub fn label_places(&self) -> Vec<f32> {
        self.ws.session.labels().iter().flat_map(|label| [label.x, label.y, if label.visible { 1.0 } else { 0.0 }]).collect()
    }

    /// The text of each label.
    pub fn label_texts(&self) -> Vec<String> {
        self.ws.session.labels().into_iter().map(|label| label.text).collect()
    }

    /// The names of every panel topic.
    pub fn topics() -> Vec<String> {
        // The strip of project tabs is the workspace's own topic.
        alidian_core::ui::TOPICS.iter().map(|t| t.to_string()).chain(std::iter::once("tabs".to_string())).collect()
    }

    /// Take up settings saved on an earlier visit.
    /// Take up saved settings. Returns the names of any that could not be
    /// read and were set back; the page keeps the old text when there are.
    pub fn settings_load(&mut self, json: &str) -> Vec<String> {
        let (settings, reset) = Settings::from_json_checked(json);
        self.ws.apply_settings(settings);
        if !reset.is_empty() {
            self.ws.session.say(&format!("Some saved settings could not be read and were set back: {}. The old ones are kept as a backup in this browser.", reset.join(", ")));
        }
        reset
    }

    // --- files being read -----------------------------------------------------

    pub fn job_begin(&mut self, name: &str) -> u32 {
        self.ws.session.job_begin(name)
    }

    pub fn job_progress(&mut self, job: u32, value: f32) {
        self.ws.session.job_progress(job, value);
    }

    /// The file was read: open it as a scene. Returns the scene's id.
    /// A file's coordinate system records (JSON from `Importer.crs_records`),
    /// handed over before `job_ready` so the cloud's opening can say what they
    /// state. Records that cannot be read count as none.
    pub fn crs_file_records(&mut self, name: &str, records: &str) {
        let records: Vec<alidian_core::io::Vlr> = serde_json::from_str(records).unwrap_or_default();
        self.ws.session.crs_file_records(name, &records);
    }

    pub fn job_ready(&mut self, job: u32, name: &str, tree: &[u8], points: f64, format: &str, warnings: Vec<String>) -> Result<u32, JsValue> {
        match self.scene_open(name, tree) {
            Ok(scene) => {
                self.ws.session.job_ready(job, scene, points.max(0.0) as u64, format, warnings);
                Ok(scene)
            }
            Err(e) => {
                let message = e.as_string().or_else(|| js_sys::Error::from(e.clone()).message().as_string()).unwrap_or_default();
                self.ws.session.job_fail(job, &message);
                Err(e)
            }
        }
    }

    /// A job that made no scene, such as an export, finished.
    pub fn job_done(&mut self, job: u32, note: &str) {
        self.ws.session.job_done(job, 0, note);
    }

    /// The clips as JSON, to hand to `Importer.export`.
    pub fn clips_json(&self) -> String {
        self.ws.session.clips_json()
    }

    /// Every measurement as a comma-separated table.
    pub fn measures_csv(&self) -> String {
        self.ws.session.measures_csv()
    }

    /// A recording folder has been read (JSON from `Sequencer.info`): show its
    /// frames as they arrive.
    pub fn recording_open(&mut self, job: u32, info: &str) -> Result<(), JsValue> {
        let v: serde_json::Value = serde_json::from_str(info).map_err(fail)?;
        let times: Vec<f64> = serde_json::from_value(v["times"].clone()).unwrap_or_default();
        let positions: Vec<[f64; 3]> = serde_json::from_value(v["positions"].clone()).unwrap_or_default();
        let has_poses = v["has_poses"].as_bool().unwrap_or(false);
        let (name, kind) = (v["name"].as_str().unwrap_or("Recording"), v["kind"].as_str().unwrap_or("Recording"));
        let count = times.len();
        self.ws.session.recording_open(name, kind, times, positions, has_poses);
        // The cameras and photos, read leniently: a camera that cannot be read is left out.
        let matrix = |v: &serde_json::Value| -> Option<glam::DMat4> {
            let a: Vec<f64> = serde_json::from_value(v.clone()).ok()?;
            (a.len() == 16 && a.iter().all(|x| x.is_finite())).then(|| glam::DMat4::from_cols_slice(&a))
        };
        let cameras: Vec<alidian_core::sequence::Camera> = v["camera_data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| Some(alidian_core::sequence::Camera { name: c["name"].as_str()?.to_string(), intrinsic: serde_json::from_value(c["intrinsic"].clone()).ok()?, from_lidar: matrix(&c["from_lidar"])?, to_reference: matrix(&c["to_reference"])? }))
            .collect();
        let poses: Vec<Option<glam::DMat4>> = v["poses"].as_array().into_iter().flatten().map(matrix).collect();
        let images: Vec<Vec<(usize, String)>> = v["images"].as_array().into_iter().flatten().map(|shots| shots.as_array().into_iter().flatten().filter_map(|i| Some((i["camera"].as_u64()? as usize, i["path"].as_str()?.to_string()))).collect()).collect();
        if !cameras.is_empty() {
            self.ws.session.recording_cameras(cameras, poses, images);
        }
        let tokens: Vec<Option<String>> = v["tokens"].as_array().into_iter().flatten().map(|t| t.as_str().map(str::to_string)).collect();
        self.ws.session.recording_source(tokens, matrix(&v["global"]));
        self.ws.session.recording_names(v["names"].as_array().into_iter().flatten().map(|n| n.as_str().unwrap_or("").to_string()).collect());
        self.ws.session.job_ready(job, u32::MAX, 0, kind, Vec::new());
        self.ws.session.job_note(job, &format!("{count} frames{}", if has_poses { ", positions known" } else { "" }));
        Ok(())
    }

    /// Frames to read now, by index. Each must be answered with
    /// `frame_ready` or `frame_failed`.
    pub fn frames_wanted(&mut self) -> Vec<u32> {
        self.ws.session.frames_wanted()
    }

    /// The tree of a frame, from `Sequencer.frame`. Returns its scene.
    pub fn frame_ready(&mut self, index: u32, tree: &[u8]) -> Result<u32, JsValue> {
        let tree = scene::tree_from_bytes(tree).map_err(fail)?;
        self.clear_bench();
        match self.ws.session.frame_ready(index as usize, tree) {
            u32::MAX => Err(fail("That frame is not wanted any more.")),
            scene => Ok(scene),
        }
    }

    pub fn frame_failed(&mut self, index: u32) {
        self.ws.session.frame_failed(index as usize);
    }

    /// Ids of drawn objects start with these random numbers from the page,
    /// so drawings from two sessions never clash.
    pub fn seed(&mut self, hi: u32, lo: u32) {
        self.ws.seed(hi, lo);
    }

    /// Analyses for the page to hand to the clouds' workers, as JSON: a list
    /// of [job number, scene, the job as JSON]. Each is given once.
    pub fn take_analyses(&mut self) -> String {
        serde_json::to_string(&self.ws.session.take_analyses()).unwrap_or_else(|_| "[]".into())
    }

    /// An analysis came back from its worker, with the cloud's index when a
    /// move built it again; a reply that cannot be read is said.
    pub fn analysis_done(&mut self, job: u32, outcome: &str, tree: Option<Vec<u8>>) {
        let tree = match tree.map(|bytes| scene::tree_from_bytes(&bytes)) {
            Some(Err(e)) => {
                self.ws.session.analysis_failed(job, &format!("the moved cloud's index could not be read: {e}"));
                return;
            }
            Some(Ok(t)) => Some(t),
            None => None,
        };
        if let Err(why) = self.ws.session.analysis_done_with(job, outcome, tree) {
            self.ws.session.analysis_failed(job, &why);
        }
    }

    /// The image to hand the worker with an analysis (an orthophoto), by name.
    pub fn analysis_image(&self, job: u32) -> Option<String> {
        self.ws.session.analysis_image(job)
    }

    /// How far an analysis has come in its worker, 0 to 1.
    pub fn analysis_progress(&mut self, job: u32, value: f32) {
        self.ws.session.analysis_progress(job, value);
    }

    /// A result's grid as an ESRI ASCII grid, for saving.
    pub fn result_grid_ascii(&self, result: u32, grid: u32) -> Option<String> {
        self.ws.session.result_grid_ascii(result, grid as usize)
    }

    /// A result's tables as CSV, for saving.
    pub fn result_csv(&self, id: u32) -> Option<String> {
        self.ws.session.result_csv(id)
    }

    /// An analysis could not be done in its worker.
    pub fn analysis_failed(&mut self, job: u32, why: &str) {
        self.ws.session.analysis_failed(job, why);
    }

    /// Every task's metrics and the total, as CSV.
    pub fn metrics_csv(&self) -> String {
        self.ws.session.metrics_csv()
    }

    /// The page's time zone, in minutes east of UTC, for times in the log.
    pub fn set_time_zone(&mut self, minutes: i32) {
        self.ws.session.set_time_zone(minutes);
    }

    /// One task as a package file for its annotator (the Lead's).
    pub fn package_json(&mut self, task: &str) -> Result<String, JsValue> {
        self.ws.session.package_json(task).map_err(fail)
    }

    /// Merge returned packages (a JSON list of their texts) into the main
    /// file; what happened is said on the status line, a refusal too.
    pub fn merge_packages(&mut self, texts: &str) {
        let texts: Vec<String> = serde_json::from_str(texts).unwrap_or_default();
        if let Err(why) = self.ws.user(|s| s.merge_packages(&texts)) {
            self.ws.session.say(&why);
        }
    }

    /// The wall-clock time now, in milliseconds since 1970, so the log can
    /// say when each change was made.
    pub fn set_epoch(&mut self, ms: f64) {
        self.ws.set_epoch(ms);
    }

    /// How a text file's columns were read (JSON from `Importer.layout`).
    pub fn job_layout(&mut self, job: u32, layout: &str) {
        if let Ok(layout) = serde_json::from_str(layout) {
            self.ws.session.job_layout(job, layout);
        }
    }

    /// Files to read again with chosen columns, as JSON `[[job, [roles...]], ...]`.
    pub fn take_rereads(&mut self) -> String {
        serde_json::to_string(&self.ws.session.take_rereads()).unwrap_or_else(|_| "[]".into())
    }

    /// Put a message on the status line, for what only the page did.
    /// One call from an agent, carried by the page from alidian-mcp; the
    /// engine's reply (JSON). The engine decides everything; the page only
    /// carries out what the reply plans (a picture, an export, an opening).
    /// The tool, its arguments as JSON text and the agent's name: arguments
    /// over the tool's limit are refused by their length, before they are read.
    /// `who` is the agent's connection as alidian-mcp tells it: agents are
    /// told apart by it, not by the name they give.
    pub fn agent_call(&mut self, tool: &str, args: &str, agent: &str, who: Option<String>) -> String {
        // Carried out in the agent's own project; a plan for the page says which.
        self.ws.agent_call(tool, args, agent, who.as_deref().unwrap_or(""))
    }

    /// The cloud `scene` came from the files of an agent's opening `step`.
    pub fn agent_opened(&mut self, step: f64, scene: u32) {
        if step.is_finite() && step >= 0.0 {
            self.ws.session.agent_opened(step as u64, scene);
        }
    }

    /// "" while agents may go on; else why not (switched off, or stopped).
    pub fn agent_gate(&self) -> String {
        self.ws.session.agent_gate()
    }

    /// How a step the page carried out ended.
    pub fn agent_done(&mut self, step: f64, ok: bool, message: &str) {
        if step.is_finite() && step >= 0.0 {
            self.ws.session.agent_done(step as u64, ok, message);
        }
    }

    /// The agents alidian-mcp says are connected; none when its socket closes.
    pub fn agent_connected(&mut self, names: Vec<String>) {
        self.ws.agent_connected(names);
    }

    /// Another tab holds alidian-mcp: said once, shown in the Agents panel.
    pub fn agent_busy(&mut self, text: &str) {
        self.ws.agent_busy(text);
    }

    /// Run a command for the agent whose opening `step` is (logged as theirs).
    pub fn agent_run(&mut self, step: f64, id: &str, args: &str) -> Result<String, JsValue> {
        if !(step.is_finite() && step >= 0.0) {
            return Err(fail("No agent's opening has that step."));
        }
        let args = serde_json::from_str(args).map_err(|_| fail("The command's arguments are not valid JSON."))?;
        self.ws.session.agent_run_as(step as u64, id, &args).map(|v| v.to_string()).map_err(|message| {
            self.ws.session.say(&message);
            fail(message)
        })
    }

    /// A recipe as a file holds it (JSON), or "" when there is none of that name.
    pub fn recipe_file(&self, name: &str) -> String {
        self.ws.session.recipe_file(name).unwrap_or_default()
    }

    /// Whether the tab is hidden.
    pub fn agent_page(&mut self, hidden: bool) {
        self.ws.agent_page(hidden);
    }

    pub fn say(&mut self, text: &str) {
        self.ws.session.say(text);
    }

    /// Everything drawn and measured, as the text of a `.alidian` project file.
    pub fn project_json(&self) -> String {
        self.ws.session.project_json()
    }

    /// Open a project the person chose, as one step Undo can take back. A
    /// refusal is said on the status line; false then.
    /// Opened into the tab in front when that holds nothing, else into a tab
    /// of its own; a file open already is brought in front.
    pub fn project_open(&mut self, text: &str, file: Option<String>) -> bool {
        self.ws.project_open(text, file.as_deref().unwrap_or(""))
    }

    /// An agent opens a project file: into its own tab when empty, else a new tab it works in.
    pub fn project_open_agent(&mut self, text: &str, file: &str, agent: &str, who: Option<String>) -> bool {
        self.ws.project_open_agent(text, file, agent, who.as_deref().unwrap_or(""))
    }

    /// A project was saved to a file under this name: no unsaved changes now.
    pub fn project_saved(&mut self, project: u32, file: &str) {
        self.ws.project_saved_in(project, file);
    }

    // --- projects in tabs ---------------------------------------------------------

    /// Work in a project for the calls that follow, until `leave`: a project's
    /// own file readers and workers report this way. False (and nothing
    /// changes) when it is no longer open.
    pub fn enter(&mut self, project: u32) -> bool {
        self.ws.enter(project)
    }

    pub fn leave(&mut self) {
        self.ws.leave();
    }

    /// The project in front.
    pub fn front(&self) -> u32 {
        self.ws.front()
    }

    /// Every project open, in the order of the tabs.
    pub fn tab_ids(&self) -> Vec<u32> {
        self.ws.tab_ids()
    }

    /// Projects closed since the last call: their readers and what was kept of them go.
    pub fn take_closed_tabs(&mut self) -> Vec<u32> {
        self.ws.take_closed_tabs()
    }

    /// Projects to keep in the browser again: they changed and stopped changing.
    pub fn keep_wanted(&self) -> Vec<u32> {
        self.ws.keep_wanted()
    }

    /// A project as the browser keeps it.
    pub fn kept(&mut self, project: u32) -> String {
        self.ws.kept(project)
    }

    /// The tabs' order and the one in front, as the browser keeps them.
    pub fn tabs_kept(&self) -> String {
        self.ws.tabs_kept()
    }

    /// Take up a project the browser kept; false when it cannot be read.
    pub fn tab_restore(&mut self, text: &str) -> bool {
        self.ws.tab_restore(text)
    }

    /// Every kept project is taken up: their order, and the one in front.
    pub fn tabs_restored(&mut self, kept: &str) {
        self.ws.tabs_restored(kept);
    }

    /// Draw one frame of a project (in front or not) with no effect of an
    /// agent's work in it, for a picture of that project.
    pub fn frame_clean_in(&mut self, project: u32, time_ms: f64) {
        if !self.ws.enter(project) {
            return self.frame_clean(time_ms);
        }
        self.ws.session.show_clean(true);
        if !self.lost {
            self.drawn = self.draw();
        }
        self.ws.session.show_clean(false);
        self.ws.leave();
    }

    /// Begin reading a file of `bytes` bytes; -1 when it is open here already (said, and brought into view).
    pub fn job_begin_file(&mut self, name: &str, bytes: f64) -> f64 {
        let bytes = if bytes.is_finite() && bytes > 0.0 { bytes as u64 } else { 0 };
        self.ws.session.job_begin_file(name, bytes).map_or(-1.0, f64::from)
    }

    /// Restore the project kept in this browser before tabs, with an empty history.
    pub fn project_restore(&mut self, text: &str) -> bool {
        match self.ws.legacy_restore(text) {
            Ok(()) => true,
            Err(message) => {
                self.ws.session.say(&format!("The drawing kept in this browser could not be read, so it was set aside. {message}"));
                false
            }
        }
    }

    /// The label list, as a file of its own.
    pub fn labels_json(&self) -> String {
        self.ws.session.label_list().taxonomy.to_json()
    }

    /// Open a label list in place of this one; a refusal is said. False then.
    pub fn labels_open(&mut self, text: &str) -> bool {
        match self.ws.user(|s| s.labels_load(text)) {
            Ok(()) => true,
            Err(message) => {
                self.ws.session.say(&message);
                false
            }
        }
    }

    /// A label export ("kitti", "kitti_tracking", "nuscenes" or "classes")
    /// as one zip archive; what it holds is said in the status line.
    pub fn label_files(&mut self, kind: &str) -> Result<Vec<u8>, JsValue> {
        let (files, message) = self.ws.session.label_files(kind).map_err(fail)?;
        let now = js_sys::Date::new_0();
        let when = alidian_core::zip::dos_time(now.get_full_year(), now.get_month() + 1, now.get_date(), now.get_hours(), now.get_minutes(), now.get_seconds());
        let zip = alidian_core::zip::store(&files, when).map_err(fail)?;
        self.ws.session.say(&message);
        Ok(zip)
    }

    /// The painted classes of a scene's points as a point export in
    /// `format` writes them; empty when nothing is painted there.
    pub fn painted_codes(&self, scene: u32, format: &str) -> Vec<u8> {
        self.ws.session.painted_codes(scene, format == "las").unwrap_or_default()
    }

    /// Every drawn object as GeoJSON, in the project's coordinate system (its note names it).
    pub fn drawing_geojson(&self) -> String {
        alidian_core::draw::export::geojson_in(&self.ws.session.drawing().objects.iter().cloned().collect::<Vec<_>>(), self.ws.session.crs())
    }

    /// The project's coordinate system as JSON, for a cloud's worker to label
    /// an export with; empty without one.
    pub fn crs_export(&self) -> String {
        self.ws.session.crs_export()
    }

    /// The project as a printable HTML page, with the date and the view's picture the page hands over.
    pub fn report_html(&self, date: String, picture: Option<String>) -> String {
        self.ws.session.report_html(&date, picture.as_deref())
    }

    /// The drawing's polygons as an OBJ file.
    pub fn drawing_obj(&self) -> String {
        alidian_core::draw::export::obj(&self.ws.session.drawing().objects.iter().cloned().collect::<Vec<_>>())
    }

    /// Every drawn object as an ASCII DXF, its coordinate system said in comments.
    pub fn drawing_dxf(&self) -> String {
        alidian_core::draw::export::dxf_in(&self.ws.session.drawing().objects.iter().cloned().collect::<Vec<_>>(), self.ws.session.crs())
    }

    /// Scenes closed since the last call; the page lets their readers go.
    pub fn take_closed(&mut self) -> Vec<u32> {
        self.ws.session.take_closed()
    }

    /// Whether a recording is open; when it closes, its reader can go.
    pub fn recording_active(&self) -> bool {
        self.ws.session.recording_active()
    }

    /// Say something about a finished file beside it, such as how it was indexed.
    pub fn job_note(&mut self, job: u32, note: &str) {
        self.ws.session.job_note(job, note);
    }

    /// Files with more points than this are indexed in parts.
    pub fn large_above(&self) -> f64 {
        self.ws.session.large_above() as f64
    }

    pub fn job_fail(&mut self, job: u32, message: &str) {
        self.ws.session.job_fail(job, message);
    }

    // --- scenes -------------------------------------------------------------

    /// Add a scene from the tree bytes an `Importer` produced. Returns its id.
    pub fn scene_open(&mut self, name: &str, tree: &[u8]) -> Result<u32, JsValue> {
        let tree = scene::tree_from_bytes(tree).map_err(fail)?;
        self.clear_bench();
        let id = self.ws.session.scene_open(name, tree);
        if id == u32::MAX {
            return Err(fail("Too many scenes are open. Close one first."));
        }
        Ok(id)
    }

    pub fn scene_close(&mut self, id: u32) {
        self.ws.session.scene_close(id);
    }

    /// Nodes to fetch now, as `scene, node` pairs, most important first.
    /// Each must be answered with `node_load` or `node_failed`.
    pub fn node_wanted(&mut self) -> Vec<u32> {
        self.ws.session.node_wanted().into_iter().flat_map(|(scene, node)| [scene, node]).collect()
    }

    pub fn node_load(&mut self, scene: u32, node: u32, bytes: &[u8]) -> Result<(), JsValue> {
        match scene::decode_node(bytes) {
            Ok(points) => {
                self.ws.session.node_load(scene, node, points);
                Ok(())
            }
            Err(e) => {
                self.ws.session.node_failed(scene, node);
                Err(fail(e))
            }
        }
    }

    pub fn node_failed(&mut self, scene: u32, node: u32) {
        self.ws.session.node_failed(scene, node);
    }

    // --- context loss -------------------------------------------------------

    pub fn context_lost(&mut self) {
        self.lost = true;
        self.renderer.on_context_lost();
    }

    pub fn context_restored(&mut self) -> Result<(), JsValue> {
        let gl = glow::Context::from_webgl2_context(webgl2(&self.canvas)?);
        self.renderer.on_context_restored(gl).map_err(fail)?;
        self.renderer.resize(self.width, self.height);
        self.lost = false;
        self.tables_rev = 0;
        for key in self.ws.session.loaded_keys() {
            self.upload_node(key);
        }
        self.upload_bench()
    }

    // --- benchmark ----------------------------------------------------------

    /// Show a made-up terrain of `n` points in 64 buffers, for timing.
    pub fn bench_fill(&mut self, n: u32) -> Result<(), JsValue> {
        self.clear_bench();
        self.bench = synth::terrain(n, 8, 1);
        self.bench_keys = (0..self.bench.len() as u32).map(|i| BENCH_SCENE << 24 | i).collect();
        let half = synth::TERRAIN_EXTENT * 0.5;
        self.ws.session.camera.fit(Vec3::new(-half, -half, -8.0), Vec3::new(half, half, 8.0));
        self.intervals.clear();
        self.cursor = 0;
        self.upload_bench()
    }

    fn clear_bench(&mut self) {
        for key in self.bench_keys.drain(..) {
            self.renderer.evict(key);
        }
        self.bench.clear();
    }

    fn upload_bench(&mut self) -> Result<(), JsValue> {
        for (tile, &key) in self.bench.iter().zip(&self.bench_keys) {
            self.renderer.upload(key, tile.base, [0.0; 3], &tile.pos, &tile.rgba, &tile.aux).map_err(fail)?;
        }
        Ok(())
    }

    /// Turn the camera a little every frame.
    pub fn bench_spin(&mut self, on: bool) {
        self.spin = on;
        self.intervals.clear();
        self.cursor = 0;
    }

    /// Draw `frames` frames back to back, waiting for the GPU after each.
    /// The caller times this to get the raw cost of a frame, free of vsync.
    pub fn bench_draw(&mut self, frames: u32) {
        if self.lost {
            return;
        }
        for _ in 0..frames.min(10_000) {
            self.ws.session.camera.orbit(0.01, 0.0);
            self.drawn = self.draw();
            self.renderer.sync();
        }
    }
}
