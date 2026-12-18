//! Point drawing: one vertex buffer per node, drawn as `gl.POINTS`.

use crate::{context, DrawStats, FrameParams};
use glam::Vec3;
use glow::HasContext;
use std::collections::BTreeMap;

/// Position (3 x f32), colour (4 x u8), aux (u32).
pub const VERTEX_BYTES: usize = 20;

/// Pack a node's columns into the vertex layout, with positions made relative
/// to `base` so they stay small and exact. Missing colours are white and
/// missing aux words are zero.
pub fn interleave(base: [f32; 3], pos: &[[f32; 3]], rgba: &[[u8; 4]], aux: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pos.len() * VERTEX_BYTES);
    for (i, p) in pos.iter().enumerate() {
        for axis in 0..3 {
            out.extend_from_slice(&(p[axis] - base[axis]).to_le_bytes());
        }
        out.extend_from_slice(rgba.get(i).unwrap_or(&[255; 4]));
        out.extend_from_slice(&aux.get(i).copied().unwrap_or(0).to_le_bytes());
    }
    out
}

struct Node {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    count: i32,
    /// The node's corner in the coordinates the camera lives in.
    world: [f32; 3],
}

type Uniform = Option<glow::UniformLocation>;

/// Where the point shader takes an agent's front from.
struct FxUniforms {
    on: Uniform,
    target: Uniform,
    center: Uniform,
    front: Uniform,
    glow: Uniform,
    ahead: Uniform,
    min: Uniform,
    max: Uniform,
    mask: Uniform,
}

pub(crate) struct PointPass {
    program: glow::Program,
    u_view_proj: Uniform,
    u_offset: Uniform,
    u_point_px: Uniform,
    u_world_size: Uniform,
    u_px_per_unit: Uniform,
    u_max_px: Uniform,
    u_round: Uniform,
    u_mode: Uniform,
    u_range: Uniform,
    u_base_z: Uniform,
    u_single: Uniform,
    u_box_count: Uniform,
    u_box_center: Uniform,
    u_box_half: Uniform,
    u_box_turn: Uniform,
    u_box_keep: Uniform,
    u_slab_count: Uniform,
    u_slab_normal: Uniform,
    u_slab_point: Uniform,
    u_slab_half: Uniform,
    u_slab_keep: Uniform,
    u_height: Uniform,
    fx: FxUniforms,
    ramp: glow::Texture,
    classes: glow::Texture,
    nodes: BTreeMap<u32, Node>,
}

/// A 256 x 1 colour table.
unsafe fn table(gl: &glow::Context, smooth: bool) -> Result<glow::Texture, String> {
    let texture = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(texture));
    let filter = if smooth { glow::LINEAR } else { glow::NEAREST } as i32;
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    let grey = [128u8; 256 * 4];
    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 256, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&grey)));
    gl.bind_texture(glow::TEXTURE_2D, None);
    Ok(texture)
}

impl PointPass {
    pub fn new(gl: &glow::Context) -> Result<PointPass, String> {
        let program = context::program(gl, include_str!("shaders/points.vert"), include_str!("shaders/points.frag"), "point")?;
        let uniform = |name: &str| unsafe { gl.get_uniform_location(program, name) };
        let pass = PointPass {
            program,
            u_view_proj: uniform("u_view_proj"),
            u_offset: uniform("u_offset"),
            u_point_px: uniform("u_point_px"),
            u_world_size: uniform("u_world_size"),
            u_px_per_unit: uniform("u_px_per_unit"),
            u_max_px: uniform("u_max_px"),
            u_round: uniform("u_round"),
            u_mode: uniform("u_mode"),
            u_range: uniform("u_range"),
            u_base_z: uniform("u_base_z"),
            u_single: uniform("u_single"),
            u_box_count: uniform("u_box_count"),
            u_box_center: uniform("u_box_center[0]"),
            u_box_half: uniform("u_box_half[0]"),
            u_box_turn: uniform("u_box_turn[0]"),
            u_box_keep: uniform("u_box_keep[0]"),
            u_slab_count: uniform("u_slab_count"),
            u_slab_normal: uniform("u_slab_normal[0]"),
            u_slab_point: uniform("u_slab_point[0]"),
            u_slab_half: uniform("u_slab_half[0]"),
            u_slab_keep: uniform("u_slab_keep[0]"),
            u_height: uniform("u_height"),
            fx: FxUniforms {
                on: uniform("u_fx_on"),
                target: uniform("u_fx_target"),
                center: uniform("u_fx_center"),
                front: uniform("u_fx_front"),
                glow: uniform("u_fx_glow"),
                ahead: uniform("u_fx_ahead"),
                min: uniform("u_fx_min"),
                max: uniform("u_fx_max"),
                mask: uniform("u_fx_mask[0]"),
            },
            ramp: unsafe { table(gl, true)? },
            classes: unsafe { table(gl, false)? },
            nodes: BTreeMap::new(),
        };
        unsafe {
            // The two tables live on texture units 0 and 1 for good.
            gl.use_program(Some(program));
            gl.uniform_1_i32(uniform("u_ramp").as_ref(), 0);
            gl.uniform_1_i32(uniform("u_classes").as_ref(), 1);
            gl.use_program(None);
        }
        Ok(pass)
    }

    /// Replace the colour ramp and the class colours.
    pub fn set_tables(&mut self, gl: &glow::Context, ramp: &[[u8; 4]; 256], classes: &[[u8; 4]; 256]) {
        unsafe {
            for (texture, colours) in [(self.ramp, ramp), (self.classes, classes)] {
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 256, 1, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(colours.as_flattened())));
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
    }

    pub fn upload(&mut self, gl: &glow::Context, key: u32, base: [f32; 3], shift: [f32; 3], pos: &[[f32; 3]], rgba: &[[u8; 4]], aux: &[u32]) -> Result<(), String> {
        self.evict(gl, key);
        if pos.is_empty() {
            return Ok(());
        }
        let bytes = interleave(base, pos, rgba, aux);
        let stride = VERTEX_BYTES as i32;
        unsafe {
            let vao = gl.create_vertex_array()?;
            let vbo = match gl.create_buffer() {
                Ok(vbo) => vbo,
                Err(e) => {
                    gl.delete_vertex_array(vao);
                    return Err(e);
                }
            };
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &bytes, glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, stride, 12);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_i32(2, 1, glow::UNSIGNED_INT, stride, 16);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            let world = [base[0] + shift[0], base[1] + shift[1], base[2] + shift[2]];
            self.nodes.insert(key, Node { vao, vbo, count: pos.len() as i32, world });
        }
        Ok(())
    }

    pub fn evict(&mut self, gl: &glow::Context, key: u32) {
        if let Some(node) = self.nodes.remove(&key) {
            unsafe {
                gl.delete_vertex_array(node.vao);
                gl.delete_buffer(node.vbo);
            }
        }
    }

    pub fn clear(&mut self, gl: &glow::Context) {
        let keys: Vec<u32> = self.nodes.keys().copied().collect();
        for key in keys {
            self.evict(gl, key);
        }
    }

    pub fn points(&self) -> u64 {
        self.nodes.values().map(|n| n.count as u64).sum()
    }

    /// Draw the nodes named by `keys`, in that order. Keys with nothing
    /// uploaded are skipped. `sizes` gives, for each key, the world size its
    /// points are grown to, or 0 (also when missing) for the set size.
    pub fn draw(&self, gl: &glow::Context, frame: &FrameParams, keys: &[u32], sizes: &[f32]) -> DrawStats {
        let mut stats = DrawStats::default();
        let view_proj = (frame.proj * frame.view_rot).to_cols_array();
        unsafe {
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.ramp));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.classes));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_matrix_4_f32_slice(self.u_view_proj.as_ref(), false, &view_proj);
            gl.uniform_1_f32(self.u_point_px.as_ref(), frame.point_px.max(1.0));
            gl.uniform_1_f32(self.u_px_per_unit.as_ref(), frame.px_per_unit.max(0.0));
            gl.uniform_1_f32(self.u_max_px.as_ref(), frame.max_px.max(1.0));
            gl.uniform_1_f32(self.u_round.as_ref(), if frame.round { 1.0 } else { 0.0 });
            gl.uniform_1_i32(self.u_mode.as_ref(), frame.mode);
            gl.uniform_2_f32(self.u_range.as_ref(), frame.range[0], frame.range[1]);
            gl.uniform_3_f32(self.u_single.as_ref(), frame.single[0], frame.single[1], frame.single[2]);
            let keep = |inside: bool| if inside { 1.0 } else { -1.0 };
            let boxes = &frame.clip.boxes[..frame.clip.boxes.len().min(4)];
            gl.uniform_1_i32(self.u_box_count.as_ref(), boxes.len() as i32);
            if !boxes.is_empty() {
                gl.uniform_3_f32_slice(self.u_box_center.as_ref(), boxes.iter().flat_map(|b| b.center).collect::<Vec<f32>>().as_slice());
                gl.uniform_3_f32_slice(self.u_box_half.as_ref(), boxes.iter().flat_map(|b| b.half).collect::<Vec<f32>>().as_slice());
                gl.uniform_2_f32_slice(self.u_box_turn.as_ref(), boxes.iter().flat_map(|b| b.turn).collect::<Vec<f32>>().as_slice());
                gl.uniform_1_f32_slice(self.u_box_keep.as_ref(), boxes.iter().map(|b| keep(b.inside)).collect::<Vec<f32>>().as_slice());
            }
            let slabs = &frame.clip.slabs[..frame.clip.slabs.len().min(4)];
            gl.uniform_1_i32(self.u_slab_count.as_ref(), slabs.len() as i32);
            if !slabs.is_empty() {
                gl.uniform_3_f32_slice(self.u_slab_normal.as_ref(), slabs.iter().flat_map(|s| s.normal).collect::<Vec<f32>>().as_slice());
                gl.uniform_3_f32_slice(self.u_slab_point.as_ref(), slabs.iter().flat_map(|s| s.point).collect::<Vec<f32>>().as_slice());
                gl.uniform_1_f32_slice(self.u_slab_half.as_ref(), slabs.iter().map(|s| s.half).collect::<Vec<f32>>().as_slice());
                gl.uniform_1_f32_slice(self.u_slab_keep.as_ref(), slabs.iter().map(|s| keep(s.inside)).collect::<Vec<f32>>().as_slice());
            }
            match frame.clip.height {
                Some((range, inside)) => gl.uniform_3_f32(self.u_height.as_ref(), range[0], range[1], keep(inside)),
                None => gl.uniform_3_f32(self.u_height.as_ref(), 0.0, 0.0, 0.0),
            }
            let fx = &frame.fx;
            let f = &self.fx;
            gl.uniform_1_i32(f.on.as_ref(), i32::from(fx.on));
            if fx.on {
                // Made relative to the eye, as the points are.
                let rel = |p: [f32; 3]| [p[0] - frame.eye.x, p[1] - frame.eye.y, p[2] - frame.eye.z];
                let (c, lo, hi) = (rel(fx.center), rel(fx.min), rel(fx.max));
                gl.uniform_1_i32(f.target.as_ref(), fx.target);
                gl.uniform_3_f32(f.center.as_ref(), c[0], c[1], c[2]);
                gl.uniform_4_f32(f.front.as_ref(), fx.front, fx.width, fx.fade, fx.grow_px);
                gl.uniform_3_f32(f.glow.as_ref(), fx.glow[0], fx.glow[1], fx.glow[2]);
                gl.uniform_4_f32(f.ahead.as_ref(), fx.ahead_rgb[0], fx.ahead_rgb[1], fx.ahead_rgb[2], fx.ahead);
                gl.uniform_3_f32(f.min.as_ref(), lo[0], lo[1], lo[2]);
                gl.uniform_3_f32(f.max.as_ref(), hi[0], hi[1], hi[2]);
                gl.uniform_1_u32_slice(f.mask.as_ref(), &fx.mask);
            }
            for (i, key) in keys.iter().enumerate() {
                let Some(node) = self.nodes.get(key) else {
                    continue;
                };
                let offset = Vec3::from(node.world) - frame.eye;
                gl.uniform_3_f32(self.u_offset.as_ref(), offset.x, offset.y, offset.z);
                gl.uniform_1_f32(self.u_base_z.as_ref(), node.world[2]);
                gl.uniform_1_f32(self.u_world_size.as_ref(), sizes.get(i).copied().unwrap_or(0.0).max(0.0));
                gl.bind_vertex_array(Some(node.vao));
                gl.draw_arrays(glow::POINTS, 0, node.count);
                stats.points += node.count as u64;
                stats.draws += 1;
            }
            gl.bind_vertex_array(None);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.use_program(None);
        }
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleave_packs_twenty_bytes_per_point_relative_to_base() {
        let pos = [[10.0_f32, 20.0, 30.0], [11.0, 22.0, 33.0]];
        let rgba = [[1u8, 2, 3, 4], [5, 6, 7, 8]];
        let aux = [0xAABBCCDD_u32, 0x11223344];
        let bytes = interleave([10.0, 20.0, 30.0], &pos, &rgba, &aux);
        assert_eq!(bytes.len(), 2 * VERTEX_BYTES);
        let f = |i: usize| f32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
        assert_eq!([f(0), f(4), f(8)], [0.0, 0.0, 0.0]);
        assert_eq!(&bytes[12..16], &[1, 2, 3, 4]);
        assert_eq!(&bytes[16..20], &0xAABBCCDD_u32.to_le_bytes());
        assert_eq!([f(20), f(24), f(28)], [1.0, 2.0, 3.0]);
        assert_eq!(&bytes[32..36], &[5, 6, 7, 8]);
        assert_eq!(&bytes[36..40], &0x11223344_u32.to_le_bytes());
    }

    #[test]
    fn interleave_fills_missing_columns() {
        let pos = [[1.0_f32, 2.0, 3.0], [4.0, 5.0, 6.0]];
        let bytes = interleave([0.0; 3], &pos, &[[9, 9, 9, 9]], &[]);
        assert_eq!(bytes.len(), 2 * VERTEX_BYTES);
        assert_eq!(&bytes[12..16], &[9, 9, 9, 9]);
        assert_eq!(&bytes[32..36], &[255, 255, 255, 255], "a point with no colour is white");
        assert_eq!(&bytes[36..40], &[0, 0, 0, 0]);
    }
}
