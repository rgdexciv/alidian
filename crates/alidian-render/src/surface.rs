//! A grid shown as a surface: one mesh, uploaded when it changes and drawn
//! with the points, so their depth shading reaches it. It is pushed a hair
//! back, so points lying on it stay in front.

use crate::context;
use glam::{Mat4, Vec3};
use glow::HasContext;

/// Position (3 x f32) and colour (4 x u8).
const VERTEX_BYTES: usize = 16;

pub(crate) struct SurfacePass {
    program: glow::Program,
    u_mvp: Option<glow::UniformLocation>,
    u_rise: Option<glow::UniformLocation>,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    count: i32,
    base: Vec3,
    /// The lowest height of the mesh, relative to its base: where it rises from.
    floor: f32,
}

impl SurfacePass {
    pub fn new(gl: &glow::Context) -> Result<SurfacePass, String> {
        let program = context::program(gl, include_str!("shaders/surface.vert"), include_str!("shaders/surface.frag"), "surface")?;
        unsafe {
            let u_mvp = gl.get_uniform_location(program, "u_mvp");
            let u_rise = gl.get_uniform_location(program, "u_rise");
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            let ebo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, VERTEX_BYTES as i32, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, VERTEX_BYTES as i32, 12);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, None);
            Ok(SurfacePass { program, u_mvp, u_rise, vao, vbo, ebo, count: 0, base: Vec3::ZERO, floor: 0.0 })
        }
    }

    /// Take a new mesh; positions are relative to `base` (session coordinates).
    pub fn upload(&mut self, gl: &glow::Context, pos: &[[f32; 3]], rgba: &[[u8; 4]], index: &[u32], base: [f32; 3]) {
        let mut bytes = Vec::with_capacity(pos.len() * VERTEX_BYTES);
        for (p, c) in pos.iter().zip(rgba) {
            for v in p {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            bytes.extend_from_slice(c);
        }
        // Only triangles whose corners all exist.
        let n = pos.len().min(rgba.len()) as u32;
        let tris: Vec<u8> = index.chunks_exact(3).filter(|t| t.iter().all(|i| *i < n)).flatten().flat_map(|i| i.to_le_bytes()).collect();
        unsafe {
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.ebo));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &tris, glow::STATIC_DRAW);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
        self.count = (tris.len() / 4) as i32;
        self.base = Vec3::from(base);
        self.floor = pos.iter().map(|p| p[2]).filter(|z| z.is_finite()).fold(f32::INFINITY, f32::min);
        if !self.floor.is_finite() {
            self.floor = 0.0;
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Draw the surface in a view whose eye is at `eye`; `view_proj` is the
    /// projection times the rotation-only view. `rise` is how far it has risen
    /// into place, 1 for all the way.
    pub fn draw(&self, gl: &glow::Context, view_proj: &Mat4, eye: Vec3, rise: f32) {
        if self.count == 0 {
            return;
        }
        let mvp = *view_proj * Mat4::from_translation(self.base - eye);
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_matrix_4_f32_slice(self.u_mvp.as_ref(), false, &mvp.to_cols_array());
            gl.uniform_2_f32(self.u_rise.as_ref(), rise.clamp(0.0, 1.0), self.floor);
            gl.enable(glow::POLYGON_OFFSET_FILL);
            gl.polygon_offset(1.0, 2.0);
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_elements(glow::TRIANGLES, self.count, glow::UNSIGNED_INT, 0);
            gl.bind_vertex_array(None);
            gl.disable(glow::POLYGON_OFFSET_FILL);
            gl.use_program(None);
        }
    }
}
