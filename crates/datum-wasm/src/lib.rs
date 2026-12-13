//! Browser bindings. The page talks to Rust only through `Engine`.

use datum_render::Renderer;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, WebGl2RenderingContext};

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct Engine {
    canvas: HtmlCanvasElement,
    renderer: Renderer,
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

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Result<Engine, JsValue> {
        let gl = glow::Context::from_webgl2_context(webgl2(&canvas)?);
        let renderer = Renderer::new(gl).map_err(|e| JsValue::from_str(&e))?;
        Ok(Engine { canvas, renderer })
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
        self.renderer.resize(w, h);
    }

    pub fn frame(&mut self, _time_ms: f64) {
        self.renderer.clear();
    }
}
