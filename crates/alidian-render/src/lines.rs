//! Coloured lines and triangles drawn over the cloud: grids, gizmos, and
//! later measurements and drawings. The geometry is built in `alidian-core`;
//! this pass only puts it on screen.

use crate::context;
use alidian_core::gizmo::Overlay;
use glam::Mat4;
use glow::HasContext;

/// Position (3 x f32) and colour (4 x u8).
const VERTEX_BYTES: usize = 16;

pub(crate) struct OverlayPass {
    program: glow::Program,
    u_view_proj: Option<glow::UniformLocation>,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    scratch: Vec<u8>,
}

impl OverlayPass {
    pub fn new(gl: &glow::Context) -> Result<OverlayPass, String> {
        let program = context::program(gl, include_str!("shaders/overlay.vert"), include_str!("shaders/overlay.frag"), "overlay")?;
        unsafe {
            let u_view_proj = gl.get_uniform_location(program, "u_view_proj");
            let vao = gl.create_vertex_array()?;
            let vbo = gl.create_buffer()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, VERTEX_BYTES as i32, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, VERTEX_BYTES as i32, 12);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            Ok(OverlayPass { program, u_view_proj, vao, vbo, scratch: Vec::new() })
        }
    }

    /// Draw an overlay whose positions are relative to the eye. `view_proj`
    /// is the projection times the rotation-only view.
    pub fn draw(&mut self, gl: &glow::Context, view_proj: &Mat4, overlay: &Overlay) {
        if overlay.lines.is_empty() && overlay.tris.is_empty() {
            return;
        }
        self.scratch.clear();
        for vertex in overlay.tris.iter().chain(&overlay.lines) {
            for c in vertex.pos {
                self.scratch.extend_from_slice(&c.to_le_bytes());
            }
            self.scratch.extend_from_slice(&vertex.rgba);
        }
        unsafe {
            gl.use_program(Some(self.program));
            gl.uniform_matrix_4_f32_slice(self.u_view_proj.as_ref(), false, &view_proj.to_cols_array());
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &self.scratch, glow::DYNAMIC_DRAW);
            if !overlay.tris.is_empty() {
                gl.draw_arrays(glow::TRIANGLES, 0, overlay.tris.len() as i32);
            }
            if !overlay.lines.is_empty() {
                gl.draw_arrays(glow::LINES, overlay.tris.len() as i32, overlay.lines.len() as i32);
            }
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.use_program(None);
        }
    }
}
