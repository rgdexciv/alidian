//! Datum renderer. Every GL call in the project lives in this crate.

use glow::HasContext;

/// Background of the 3D view, `#0B0D10`.
pub const CLEAR: [f32; 3] = [11.0 / 255.0, 13.0 / 255.0, 16.0 / 255.0];

pub struct Renderer {
    gl: glow::Context,
    width: i32,
    height: i32,
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Renderer, String> {
        Ok(Renderer { gl, width: 1, height: 1 })
    }

    /// Size of the drawing buffer in device pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1) as i32;
        self.height = height.max(1) as i32;
    }

    pub fn clear(&mut self) {
        let gl = &self.gl;
        unsafe {
            gl.viewport(0, 0, self.width, self.height);
            gl.clear_color(CLEAR[0], CLEAR[1], CLEAR[2], 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
        }
    }
}
