//! Datum renderer. Every GL call in the project lives in this crate.
//!
//! The renderer keeps no copy of the data it is given. When the browser takes
//! the GL context away and gives it back, the owner of the data uploads it
//! again.

mod context;
mod points;

use glam::{Mat4, Vec3};
use glow::HasContext;
use points::PointPass;

pub use points::{interleave, VERTEX_BYTES};

/// Background of the 3D view, `#0B0D10`.
pub const CLEAR: [f32; 3] = [11.0 / 255.0, 13.0 / 255.0, 16.0 / 255.0];

/// What one frame is drawn with.
pub struct FrameParams {
    /// Rotation-only view (eye at the origin).
    pub view_rot: Mat4,
    pub proj: Mat4,
    pub eye: Vec3,
    /// Point size in device pixels.
    pub point_px: f32,
    /// Above 0, points have a world size: on-screen size is `atten / distance`.
    pub atten: f32,
    pub max_px: f32,
    pub round: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawStats {
    pub points: u64,
    pub draws: u32,
}

pub struct Renderer {
    gl: glow::Context,
    width: i32,
    height: i32,
    /// `None` while the GL context is lost.
    points: Option<PointPass>,
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Renderer, String> {
        let points = PointPass::new(&gl)?;
        Ok(Renderer { gl, width: 1, height: 1, points: Some(points) })
    }

    /// Size of the drawing buffer in device pixels.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1) as i32;
        self.height = height.max(1) as i32;
    }

    /// Hand a node's points to the GPU, replacing any node with the same key.
    /// `pos` and the node's corner `base` are in the scene's own coordinates;
    /// `shift` moves the scene to where the camera lives.
    pub fn upload(&mut self, key: u32, base: [f32; 3], shift: [f32; 3], pos: &[[f32; 3]], rgba: &[[u8; 4]], aux: &[u32]) -> Result<(), String> {
        match self.points.as_mut() {
            Some(pass) => pass.upload(&self.gl, key, base, shift, pos, rgba, aux),
            None => Ok(()),
        }
    }

    pub fn evict(&mut self, key: u32) {
        if let Some(pass) = self.points.as_mut() {
            pass.evict(&self.gl, key);
        }
    }

    pub fn evict_all(&mut self) {
        if let Some(pass) = self.points.as_mut() {
            pass.clear(&self.gl);
        }
    }

    /// Points currently on the GPU.
    pub fn points(&self) -> u64 {
        self.points.as_ref().map_or(0, PointPass::points)
    }

    /// Clear the view and draw the nodes named by `keys`, in that order.
    pub fn draw(&mut self, frame: &FrameParams, keys: &[u32]) -> DrawStats {
        let Some(pass) = self.points.as_ref() else {
            return DrawStats::default();
        };
        let gl = &self.gl;
        unsafe {
            gl.viewport(0, 0, self.width, self.height);
            gl.clear_color(CLEAR[0], CLEAR[1], CLEAR[2], 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
        }
        pass.draw(gl, frame, keys)
    }

    /// Block until the GPU has finished everything asked of it so far.
    /// Only for benchmarks: it stalls the pipeline.
    pub fn sync(&self) {
        let mut px = [0u8; 4];
        unsafe {
            self.gl.read_pixels(0, 0, 1, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut px)));
        }
    }

    /// The browser took the context away: every GL handle is now dead.
    pub fn on_context_lost(&mut self) {
        self.points = None;
    }

    /// The browser gave the context back, empty. The caller uploads its
    /// nodes again after this.
    pub fn on_context_restored(&mut self, gl: glow::Context) -> Result<(), String> {
        self.gl = gl;
        self.points = Some(PointPass::new(&self.gl)?);
        Ok(())
    }
}
