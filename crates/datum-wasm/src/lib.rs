//! Browser bindings. The page talks to Rust only through `Engine`.

use datum_core::camera::Camera;
use datum_core::synth::{self, Tile};
use datum_render::{DrawStats, FrameParams, Renderer};
use glam::Vec3;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// How many frame intervals the frame-time median looks back over.
const INTERVALS: usize = 60;

#[wasm_bindgen]
pub struct Engine {
    canvas: HtmlCanvasElement,
    renderer: Renderer,
    camera: Camera,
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

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Result<Engine, JsValue> {
        let gl = glow::Context::from_webgl2_context(webgl2(&canvas)?);
        let renderer = Renderer::new(gl).map_err(|e| JsValue::from_str(&e))?;
        Ok(Engine {
            canvas,
            renderer,
            camera: Camera::default(),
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
            self.camera.orbit(0.01, 0.0);
        }
        self.drawn = self.draw();
    }

    fn draw(&mut self) -> DrawStats {
        let aspect = self.width as f32 / self.height.max(1) as f32;
        let frame = FrameParams {
            view_rot: self.camera.view_rot(),
            proj: self.camera.proj(aspect),
            eye: self.camera.eye(),
            point_px: self.point_px,
            atten: 0.0,
            max_px: 64.0,
            round: self.round,
        };
        self.renderer.draw(&frame)
    }

    /// `{ "points", "draws", "frame_ms" }`: what the last frame drew and the
    /// median time between the last 60 frames.
    pub fn stats(&self) -> String {
        serde_json::json!({
            "points": self.drawn.points,
            "draws": self.drawn.draws,
            "frame_ms": median(&self.intervals),
            "loaded": self.renderer.points(),
            "lost": self.lost,
        })
        .to_string()
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.camera.orbit(dx, dy);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.camera.pan(dx, dy, self.height as f32);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.camera.zoom(factor);
    }

    /// Point size in device pixels and whether points are drawn round.
    pub fn set_look(&mut self, point_px: f32, round: bool) {
        if point_px.is_finite() {
            self.point_px = point_px.clamp(1.0, 64.0);
        }
        self.round = round;
    }

    // --- context loss ------------------------------------------------------

    pub fn context_lost(&mut self) {
        self.lost = true;
        self.renderer.on_context_lost();
    }

    pub fn context_restored(&mut self) -> Result<(), JsValue> {
        let gl = glow::Context::from_webgl2_context(webgl2(&self.canvas)?);
        self.renderer.on_context_restored(gl).map_err(|e| JsValue::from_str(&e))?;
        self.renderer.resize(self.width, self.height);
        self.lost = false;
        self.upload_bench()
    }

    // --- benchmark ---------------------------------------------------------

    /// Replace the scene with a made-up terrain of `n` points in 64 buffers.
    pub fn bench_fill(&mut self, n: u32) -> Result<(), JsValue> {
        self.bench = synth::terrain(n, 8, 1);
        self.renderer.evict_all();
        let half = synth::TERRAIN_EXTENT * 0.5;
        self.camera.fit(Vec3::new(-half, -half, -8.0), Vec3::new(half, half, 8.0));
        self.intervals.clear();
        self.cursor = 0;
        self.upload_bench()
    }

    fn upload_bench(&mut self) -> Result<(), JsValue> {
        for (key, tile) in self.bench.iter().enumerate() {
            self.renderer
                .upload(key as u32, tile.base, &tile.pos, &tile.rgba, &tile.aux)
                .map_err(|e| JsValue::from_str(&e))?;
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
            self.camera.orbit(0.01, 0.0);
            self.drawn = self.draw();
            self.renderer.sync();
        }
    }
}
