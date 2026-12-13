//! Datum renderer. Every GL call in the project lives in this crate.
//!
//! The renderer keeps no copy of the data it is given. When the browser takes
//! the GL context away and gives it back, the owner of the data uploads it
//! again.

mod context;
mod lines;
mod points;

use datum_core::gizmo::Overlay;
use glam::{Mat4, Vec3};
use glow::HasContext;
use lines::OverlayPass;
use points::PointPass;

pub use points::{interleave, VERTEX_BYTES};

/// Background of the 3D view, `#0B0D10`.
pub const CLEAR: [f32; 3] = [11.0 / 255.0, 13.0 / 255.0, 16.0 / 255.0];
/// The line between split views, `#262B33`.
pub const DIVIDER: [f32; 3] = [38.0 / 255.0, 43.0 / 255.0, 51.0 / 255.0];

/// What one view is drawn with.
#[derive(Clone)]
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

/// A small view of its own drawn on top of a view, such as the view cube.
pub struct Inset<'a> {
    /// x, y, width, height in canvas pixels, y from the top.
    pub rect: [f32; 4],
    pub view_rot: Mat4,
    pub proj: Mat4,
    pub overlay: &'a Overlay,
}

/// One view of the canvas.
pub struct ViewDraw<'a> {
    /// x, y, width, height in canvas pixels, y from the top.
    pub rect: [f32; 4],
    pub frame: FrameParams,
    /// Nodes to draw, in order.
    pub keys: &'a [u32],
    /// Drawn after the points, see-through, and hidden where points are
    /// nearer: the ground grid.
    pub under: Option<&'a Overlay>,
    pub inset: Option<Inset<'a>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawStats {
    pub points: u64,
    pub draws: u32,
}

/// GL objects, rebuilt when the context comes back.
struct Passes {
    points: PointPass,
    overlay: OverlayPass,
}

pub struct Renderer {
    gl: glow::Context,
    width: i32,
    height: i32,
    /// `None` while the GL context is lost.
    passes: Option<Passes>,
}

fn passes(gl: &glow::Context) -> Result<Passes, String> {
    Ok(Passes { points: PointPass::new(gl)?, overlay: OverlayPass::new(gl)? })
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Renderer, String> {
        let passes = passes(&gl)?;
        Ok(Renderer { gl, width: 1, height: 1, passes: Some(passes) })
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
        match self.passes.as_mut() {
            Some(p) => p.points.upload(&self.gl, key, base, shift, pos, rgba, aux),
            None => Ok(()),
        }
    }

    pub fn evict(&mut self, key: u32) {
        if let Some(p) = self.passes.as_mut() {
            p.points.evict(&self.gl, key);
        }
    }

    pub fn evict_all(&mut self) {
        if let Some(p) = self.passes.as_mut() {
            p.points.clear(&self.gl);
        }
    }

    /// Points currently on the GPU.
    pub fn points(&self) -> u64 {
        self.passes.as_ref().map_or(0, |p| p.points.points())
    }

    /// A rectangle given from the top left, as GL wants it: whole pixels,
    /// measured from the bottom left, kept inside the canvas.
    fn gl_rect(&self, rect: [f32; 4]) -> [i32; 4] {
        let x = (rect[0].round() as i32).clamp(0, self.width);
        let top = (rect[1].round() as i32).clamp(0, self.height);
        let right = ((rect[0] + rect[2]).round() as i32).clamp(x, self.width);
        let bottom = ((rect[1] + rect[3]).round() as i32).clamp(top, self.height);
        [x, self.height - bottom, right - x, bottom - top]
    }

    /// Clear the canvas and draw every view.
    pub fn draw_views(&mut self, views: &[ViewDraw<'_>]) -> DrawStats {
        let mut stats = DrawStats::default();
        let rects: Vec<[i32; 4]> = views.iter().map(|v| self.gl_rect(v.rect)).collect();
        let insets: Vec<Option<[i32; 4]>> = views.iter().map(|v| v.inset.as_ref().map(|i| self.gl_rect(i.rect))).collect();
        let Some(passes) = self.passes.as_mut() else {
            return stats;
        };
        let gl = &self.gl;
        let split = views.len() > 1;
        unsafe {
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, self.width, self.height);
            // What shows between split views is the divider.
            let back = if split { DIVIDER } else { CLEAR };
            gl.clear_color(back[0], back[1], back[2], 1.0);
            gl.depth_mask(true);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.clear_color(CLEAR[0], CLEAR[1], CLEAR[2], 1.0);

            for ((view, rect), inset_rect) in views.iter().zip(&rects).zip(&insets) {
                // Leave a one-pixel line on the right and bottom of a split view.
                let gap = i32::from(split);
                let (x, y, w, h) = (rect[0], rect[1] + gap, (rect[2] - gap).max(0), (rect[3] - gap).max(0));
                if w == 0 || h == 0 {
                    continue;
                }
                gl.scissor(x, y, w, h);
                gl.viewport(rect[0], rect[1], rect[2], rect[3]);
                if split {
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
                gl.disable(glow::BLEND);
                let drawn = passes.points.draw(gl, &view.frame, view.keys);
                stats.points += drawn.points;
                stats.draws += drawn.draws;

                let view_proj = view.frame.proj * view.frame.view_rot;
                if let Some(under) = view.under {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                    gl.depth_mask(false);
                    passes.overlay.draw(gl, &view_proj, under);
                    gl.depth_mask(true);
                    gl.disable(glow::BLEND);
                }
                if let (Some(inset), Some(r)) = (&view.inset, inset_rect) {
                    if r[2] > 0 && r[3] > 0 {
                        gl.scissor(r[0], r[1], r[2], r[3]);
                        gl.viewport(r[0], r[1], r[2], r[3]);
                        gl.clear(glow::DEPTH_BUFFER_BIT);
                        passes.overlay.draw(gl, &(inset.proj * inset.view_rot), inset.overlay);
                    }
                }
            }
            gl.disable(glow::SCISSOR_TEST);
        }
        stats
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
        self.passes = None;
    }

    /// The browser gave the context back, empty. The caller uploads its
    /// nodes again after this.
    pub fn on_context_restored(&mut self, gl: glow::Context) -> Result<(), String> {
        self.gl = gl;
        self.passes = Some(passes(&self.gl)?);
        Ok(())
    }
}
