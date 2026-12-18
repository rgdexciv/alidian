//! Depth shading. The cloud is drawn into an off-screen target that keeps its
//! depth, and a second pass copies it to the canvas, darkening each pixel by
//! how much nearer its neighbours are.

use crate::context;
use glow::HasContext;

type Uniform = Option<glow::UniformLocation>;

pub(crate) struct Target {
    framebuffer: glow::Framebuffer,
    color: glow::Texture,
    depth: glow::Texture,
    size: (i32, i32),
}

pub(crate) struct EdlPass {
    program: glow::Program,
    u_texel: Uniform,
    u_strength: Uniform,
    u_near: Uniform,
    u_far: Uniform,
    u_ortho: Uniform,
    /// A vertex array with nothing in it: the pass draws one triangle made
    /// from vertex numbers alone, and WebGL still wants an array bound.
    empty: glow::VertexArray,
    target: Option<Target>,
}

unsafe fn texture(gl: &glow::Context, internal: u32, format: u32, ty: u32, w: i32, h: i32) -> Result<glow::Texture, String> {
    let texture = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(texture));
    for (name, value) in [(glow::TEXTURE_MIN_FILTER, glow::NEAREST), (glow::TEXTURE_MAG_FILTER, glow::NEAREST), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
        gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
    }
    gl.tex_image_2d(glow::TEXTURE_2D, 0, internal as i32, w, h, 0, format, ty, glow::PixelUnpackData::Slice(None));
    gl.bind_texture(glow::TEXTURE_2D, None);
    Ok(texture)
}

impl EdlPass {
    pub fn new(gl: &glow::Context) -> Result<EdlPass, String> {
        let program = context::program(gl, include_str!("shaders/screen.vert"), include_str!("shaders/edl.frag"), "depth shading")?;
        unsafe {
            let uniform = |name: &str| gl.get_uniform_location(program, name);
            gl.use_program(Some(program));
            gl.uniform_1_i32(uniform("u_color").as_ref(), 0);
            gl.uniform_1_i32(uniform("u_depth").as_ref(), 1);
            gl.use_program(None);
            Ok(EdlPass { program, u_texel: uniform("u_texel"), u_strength: uniform("u_strength"), u_near: uniform("u_near"), u_far: uniform("u_far"), u_ortho: uniform("u_ortho"), empty: gl.create_vertex_array()?, target: None })
        }
    }

    fn release(&mut self, gl: &glow::Context) {
        if let Some(target) = self.target.take() {
            unsafe {
                gl.delete_framebuffer(target.framebuffer);
                gl.delete_texture(target.color);
                gl.delete_texture(target.depth);
            }
        }
    }

    /// Make the off-screen target the place drawing goes, building it (again)
    /// if the canvas changed size. False when it could not be built; drawing
    /// then goes straight to the canvas without shading.
    pub fn begin(&mut self, gl: &glow::Context, w: i32, h: i32) -> bool {
        if self.target.as_ref().is_some_and(|t| t.size != (w, h)) {
            self.release(gl);
        }
        if self.target.is_none() {
            self.target = unsafe { Self::build(gl, w, h) };
        }
        match &self.target {
            Some(target) => {
                unsafe { gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer)) };
                true
            }
            None => false,
        }
    }

    unsafe fn build(gl: &glow::Context, w: i32, h: i32) -> Option<Target> {
        let color = texture(gl, glow::RGBA8, glow::RGBA, glow::UNSIGNED_BYTE, w, h).ok()?;
        let depth = match texture(gl, glow::DEPTH_COMPONENT24, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, w, h) {
            Ok(depth) => depth,
            Err(_) => {
                gl.delete_texture(color);
                return None;
            }
        };
        let Ok(framebuffer) = gl.create_framebuffer() else {
            gl.delete_texture(color);
            gl.delete_texture(depth);
            return None;
        };
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(framebuffer));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(color), 0);
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(depth), 0);
        let complete = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        if !complete {
            gl.delete_framebuffer(framebuffer);
            gl.delete_texture(color);
            gl.delete_texture(depth);
            return None;
        }
        Some(Target { framebuffer, color, depth, size: (w, h) })
    }

    /// Copy the off-screen picture to whatever is bound now, shaded. The
    /// caller sets the scissor to the view being copied; `near`, `far` and
    /// `ortho` are that view's.
    pub fn resolve(&self, gl: &glow::Context, strength: f32, near: f32, far: f32, ortho: bool) {
        let Some(target) = &self.target else {
            return;
        };
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_2_f32(self.u_texel.as_ref(), 1.0 / target.size.0.max(1) as f32, 1.0 / target.size.1.max(1) as f32);
            gl.uniform_1_f32(self.u_strength.as_ref(), strength);
            gl.uniform_1_f32(self.u_near.as_ref(), near);
            gl.uniform_1_f32(self.u_far.as_ref(), far);
            gl.uniform_1_f32(self.u_ortho.as_ref(), if ortho { 1.0 } else { 0.0 });
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(target.depth));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(target.color));
            gl.bind_vertex_array(Some(self.empty));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.use_program(None);
        }
    }
}
