//! Browser bindings. The page talks to Rust only through `Engine` (the view)
//! and `Importer` (file reading, in a worker).

mod importer;
mod jsfile;

use datum_core::scene;
use datum_core::session::Session;
use datum_core::synth::{self, Tile};
use datum_render::{DrawStats, FrameParams, Renderer};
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
    session: Session,
    lost: bool,
    width: u32,
    height: u32,

    point_px: f32,
    round: bool,

    last_time: f64,
    intervals: Vec<f32>,
    cursor: usize,
    drawn: DrawStats,

    bench: Vec<Tile>,
    bench_keys: Vec<u32>,
    spin: bool,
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
            session: Session::new(),
            lost: false,
            width: 1,
            height: 1,
            point_px: 2.0,
            round: true,
            last_time: 0.0,
            intervals: Vec::with_capacity(INTERVALS),
            cursor: 0,
            drawn: DrawStats::default(),
            bench: Vec::new(),
            bench_keys: Vec::new(),
            spin: false,
        })
    }

    pub fn version() -> String {
        datum_core::VERSION.to_string()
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
    }

    /// Draw one frame. `time_ms` is the animation-frame timestamp.
    pub fn frame(&mut self, time_ms: f64) {
        if self.last_time > 0.0 && time_ms > self.last_time {
            let interval = (time_ms - self.last_time) as f32;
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
            self.session.camera.orbit(0.01, 0.0);
        }
        self.drawn = self.draw();
    }

    fn aspect(&self) -> f32 {
        self.width as f32 / self.height.max(1) as f32
    }

    fn draw(&mut self) -> DrawStats {
        self.session.update(self.aspect(), self.height as f32);
        self.sync_gpu();
        let camera = &self.session.camera;
        let frame = FrameParams {
            view_rot: camera.view_rot(),
            proj: camera.proj(self.aspect()),
            eye: camera.eye(),
            point_px: self.point_px,
            atten: 0.0,
            max_px: 64.0,
            round: self.round,
        };
        let keys = if self.bench_keys.is_empty() { self.session.draw_keys() } else { &self.bench_keys };
        self.renderer.draw(&frame, keys)
    }

    /// Bring the GPU in step with what the session holds in memory.
    fn sync_gpu(&mut self) {
        for key in self.session.take_evictions() {
            self.renderer.evict(key);
        }
        for key in self.session.take_uploads() {
            self.upload_node(key);
        }
    }

    fn upload_node(&mut self, key: u32) {
        if let Some(node) = self.session.node(key) {
            // A failed upload leaves the node undrawn; the next context
            // restore tries again.
            let _ = self.renderer.upload(key, node.base, node.shift, &node.points.pos, &node.points.gpu_rgba(), &node.points.gpu_aux());
        }
    }

    /// What the last frame drew, the median time between the last 60 frames,
    /// and what is held.
    pub fn stats(&self) -> String {
        let total: u64 = self.session.scenes().map(|(_, s)| s.tree.total).sum();
        serde_json::json!({
            "points": self.drawn.points,
            "draws": self.drawn.draws,
            "frame_ms": median(&self.intervals),
            "loaded": self.renderer.points(),
            "lost": self.lost,
            "scenes": self.session.scenes().count(),
            "total": total,
            "held_mb": self.session.cpu_bytes() as f64 / f64::from(1 << 20),
        })
        .to_string()
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.session.camera.orbit(dx, dy);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let h = self.height as f32;
        self.session.camera.pan(dx, dy, h);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.session.camera.zoom(factor);
    }

    /// Point size in device pixels and whether points are drawn round.
    pub fn set_look(&mut self, point_px: f32, round: bool) {
        if point_px.is_finite() {
            self.point_px = point_px.clamp(1.0, 64.0);
        }
        self.round = round;
    }

    // --- scenes -------------------------------------------------------------

    /// Add a scene from the tree bytes an `Importer` produced. Returns its id.
    pub fn scene_open(&mut self, name: &str, tree: &[u8]) -> Result<u32, JsValue> {
        let tree = scene::tree_from_bytes(tree).map_err(fail)?;
        self.clear_bench();
        let id = self.session.scene_open(name, tree);
        if id == u32::MAX {
            return Err(fail("Too many scenes are open. Close one first."));
        }
        Ok(id)
    }

    pub fn scene_close(&mut self, id: u32) {
        self.session.scene_close(id);
    }

    /// Nodes to fetch now, as `scene, node` pairs, most important first.
    /// Each must be answered with `node_load` or `node_failed`.
    pub fn node_wanted(&mut self) -> Vec<u32> {
        self.session.node_wanted().into_iter().flat_map(|(scene, node)| [scene, node]).collect()
    }

    pub fn node_load(&mut self, scene: u32, node: u32, bytes: &[u8]) -> Result<(), JsValue> {
        match scene::decode_node(bytes) {
            Ok(points) => {
                self.session.node_load(scene, node, points);
                Ok(())
            }
            Err(e) => {
                self.session.node_failed(scene, node);
                Err(fail(e))
            }
        }
    }

    pub fn node_failed(&mut self, scene: u32, node: u32) {
        self.session.node_failed(scene, node);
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
        for key in self.session.loaded_keys() {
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
        self.session.camera.fit(Vec3::new(-half, -half, -8.0), Vec3::new(half, half, 8.0));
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
            self.session.camera.orbit(0.01, 0.0);
            self.drawn = self.draw();
            self.renderer.sync();
        }
    }
}
