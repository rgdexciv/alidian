//! Alidian renderer. Every GL call in the project lives in this crate.
//!
//! The renderer keeps no copy of the data it is given. When the browser takes
//! the GL context away and gives it back, the owner of the data uploads it
//! again.

mod context;
mod edl;
mod lines;
mod points;
mod surface;

use alidian_core::clip::GpuClips;
use alidian_core::gizmo::Overlay;
use alidian_core::show::PointFx;
use edl::EdlPass;
use glam::{Mat4, Vec3};
use glow::HasContext;
use lines::OverlayPass;
use points::PointPass;
use surface::SurfacePass;

pub use points::{interleave, VERTEX_BYTES};

/// What one view is drawn with.
#[derive(Clone)]
pub struct FrameParams {
    /// Rotation-only view (eye at the origin).
    pub view_rot: Mat4,
    pub proj: Mat4,
    pub eye: Vec3,
    /// Point size in device pixels.
    pub point_px: f32,
    /// The largest a point grown to close gaps may get.
    pub max_px: f32,
    pub round: bool,
    /// Pixels a world unit covers at distance 1, or everywhere in a flat view.
    pub px_per_unit: f32,
    /// How points are coloured, as the shader numbers the modes.
    pub mode: i32,
    /// The values at the two ends of the colour ramp.
    pub range: [f32; 2],
    pub single: [f32; 3],
    /// The view's depth range and kind, for depth shading.
    pub near: f32,
    pub far: f32,
    pub ortho: bool,
    /// Clips the shader applies, relative to this view's eye.
    pub clip: GpuClips,
    /// An agent's work running through the points, in session coordinates.
    pub fx: PointFx,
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
    /// For each key, the world size its points are grown to, or 0.
    pub sizes: &'a [f32],
    /// Drawn after the points, see-through, and hidden where points are
    /// nearer: the ground grid.
    pub under: Option<&'a Overlay>,
    /// Drawn last and never hidden by the cloud: measurements and drawings.
    pub over: Option<&'a Overlay>,
    /// Whether the surface (a grid shown in the view) is drawn here, and how far it has risen into place.
    pub surface: bool,
    pub rise: f32,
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
    edl: EdlPass,
    surface: SurfacePass,
}

/// The surface's mesh, kept to upload again when the context comes back.
struct SurfaceData {
    pos: Vec<[f32; 3]>,
    rgba: Vec<[u8; 4]>,
    index: Vec<u32>,
    base: [f32; 3],
}

pub struct Renderer {
    gl: glow::Context,
    width: i32,
    height: i32,
    /// `None` while the GL context is lost.
    passes: Option<Passes>,
    surface: Option<SurfaceData>,
}

fn passes(gl: &glow::Context) -> Result<Passes, String> {
    Ok(Passes { points: PointPass::new(gl)?, overlay: OverlayPass::new(gl)?, edl: EdlPass::new(gl)?, surface: SurfacePass::new(gl)? })
}

/// The line between split views: a step away from the background, lighter on
/// a dark one and darker on a light one.
fn divider(background: [f32; 3]) -> [f32; 3] {
    let light = background[0] + background[1] + background[2] > 1.5;
    background.map(|c| if light { c - 0.14 } else { c + 0.11 })
}

impl Renderer {
    pub fn new(gl: glow::Context) -> Result<Renderer, String> {
        let passes = passes(&gl)?;
        Ok(Renderer { gl, width: 1, height: 1, passes: Some(passes), surface: None })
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

    /// Replace the colour ramp and the colour of each class.
    pub fn set_tables(&mut self, ramp: &[[u8; 4]; 256], classes: &[[u8; 4]; 256]) {
        if let Some(p) = self.passes.as_mut() {
            p.points.set_tables(&self.gl, ramp, classes);
        }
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

    /// Clear the canvas and draw every view. `edl` is the strength of the
    /// depth shading, 0 for none.
    /// The surface to draw (a grid shown in the view), or none.
    pub fn set_surface(&mut self, mesh: Option<(&[[f32; 3]], &[[u8; 4]], &[u32], [f32; 3])>) {
        self.surface = mesh.map(|(pos, rgba, index, base)| SurfaceData { pos: pos.to_vec(), rgba: rgba.to_vec(), index: index.to_vec(), base });
        self.upload_surface();
    }

    fn upload_surface(&mut self) {
        let Some(passes) = self.passes.as_mut() else {
            return;
        };
        match &self.surface {
            Some(s) => passes.surface.upload(&self.gl, &s.pos, &s.rgba, &s.index, s.base),
            None => passes.surface.clear(),
        }
    }

    pub fn draw_views(&mut self, views: &[ViewDraw<'_>], edl: f32, background: [f32; 3]) -> DrawStats {
        let mut stats = DrawStats::default();
        let rects: Vec<[i32; 4]> = views.iter().map(|v| self.gl_rect(v.rect)).collect();
        let insets: Vec<Option<[i32; 4]>> = views.iter().map(|v| v.inset.as_ref().map(|i| self.gl_rect(i.rect))).collect();
        let (width, height) = (self.width, self.height);
        let Some(passes) = self.passes.as_mut() else {
            return stats;
        };
        let gl = &self.gl;
        let split = views.len() > 1;
        unsafe {
            // With depth shading the cloud is drawn off screen first.
            let shaded = edl > 0.0 && passes.edl.begin(gl, width, height);
            if !shaded {
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            }
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, width, height);
            // What shows between split views is the divider.
            let back = if split { divider(background) } else { background };
            gl.clear_color(back[0], back[1], back[2], 1.0);
            gl.depth_mask(true);
            gl.clear(glow::COLOR_BUFFER_BIT | glow::DEPTH_BUFFER_BIT);
            gl.enable(glow::SCISSOR_TEST);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.clear_color(background[0], background[1], background[2], 1.0);

            // Leave a one-pixel line on the right and bottom of a split view.
            let gap = i32::from(split);
            let inner = |rect: &[i32; 4]| (rect[0], rect[1] + gap, (rect[2] - gap).max(0), (rect[3] - gap).max(0));

            for (view, rect) in views.iter().zip(&rects) {
                let (x, y, w, h) = inner(rect);
                if w == 0 || h == 0 {
                    continue;
                }
                gl.scissor(x, y, w, h);
                gl.viewport(rect[0], rect[1], rect[2], rect[3]);
                if split {
                    gl.clear(glow::COLOR_BUFFER_BIT);
                }
                gl.disable(glow::BLEND);
                let drawn = passes.points.draw(gl, &view.frame, view.keys, view.sizes);
                stats.points += drawn.points;
                stats.draws += drawn.draws;
                if view.surface {
                    passes.surface.draw(gl, &(view.frame.proj * view.frame.view_rot), view.frame.eye, view.rise);
                }
                if let Some(under) = view.under {
                    gl.enable(glow::BLEND);
                    gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
                    gl.depth_mask(false);
                    passes.overlay.draw(gl, &(view.frame.proj * view.frame.view_rot), under);
                    gl.depth_mask(true);
                    gl.disable(glow::BLEND);
                }
            }

            if shaded {
                // Copy to the canvas, each view shaded with its own depth range.
                gl.bind_framebuffer(glow::FRAMEBUFFER, None);
                gl.viewport(0, 0, width, height);
                gl.disable(glow::DEPTH_TEST);
                gl.disable(glow::BLEND);
                for (view, rect) in views.iter().zip(&rects) {
                    gl.scissor(rect[0], rect[1], rect[2], rect[3]);
                    passes.edl.resolve(gl, edl, view.frame.near, view.frame.far, view.frame.ortho);
                }
                gl.enable(glow::DEPTH_TEST);
            }

            // Things that must stay visible go on top of the finished picture.
            gl.disable(glow::DEPTH_TEST);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            for (view, rect) in views.iter().zip(&rects) {
                let (x, y, w, h) = inner(rect);
                if let (Some(over), true) = (view.over, w > 0 && h > 0) {
                    gl.scissor(x, y, w, h);
                    gl.viewport(rect[0], rect[1], rect[2], rect[3]);
                    passes.overlay.draw(gl, &(view.frame.proj * view.frame.view_rot), over);
                }
            }
            gl.disable(glow::BLEND);
            gl.enable(glow::DEPTH_TEST);

            for (view, inset_rect) in views.iter().zip(&insets) {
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
    /// nodes and colour tables again after this.
    pub fn on_context_restored(&mut self, gl: glow::Context) -> Result<(), String> {
        self.gl = gl;
        self.passes = Some(passes(&self.gl)?);
        self.upload_surface();
        Ok(())
    }
}
