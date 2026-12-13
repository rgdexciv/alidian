//! Choosing which nodes to draw for a view, within a point budget.

use super::{Octree, NONE};
use crate::camera::Camera;
use crate::math::Frustum;
use glam::{Mat4, Vec3};
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// What the selection needs to know about a view.
#[derive(Clone, Debug)]
pub struct LodView {
    /// Projection times full view, in scene space.
    pub view_proj: Mat4,
    pub eye: Vec3,
    /// Pixels a one-metre object covers at one metre (perspective).
    pub px_at_one: f32,
    /// Pixels per metre everywhere, when the view is orthographic.
    pub ortho_px: Option<f32>,
}

impl LodView {
    pub fn new(camera: &Camera, aspect: f32, viewport_h: f32) -> LodView {
        let half = (camera.fov_y * 0.5).tan().max(1e-6);
        LodView {
            view_proj: camera.proj(aspect) * camera.view(),
            eye: camera.eye(),
            px_at_one: viewport_h / (2.0 * half),
            ortho_px: camera.ortho.then(|| viewport_h / (2.0 * camera.dist.max(1e-6) * half)),
        }
    }

    /// Roughly how many pixels wide a cube appears.
    fn pixels(&self, min: [f32; 3], size: f32) -> f32 {
        if let Some(px) = self.ortho_px {
            return size * px;
        }
        let center = Vec3::from(min) + Vec3::splat(size * 0.5);
        // Distance to the near side of the cube's bounding ball; a cube the
        // eye is inside counts as very close.
        let near = ((center - self.eye).length() - size * 0.866).max(size * 0.05);
        size * self.px_at_one / near
    }
}

struct Entry {
    pixels: f32,
    node: u32,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Entry) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Entry) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    fn cmp(&self, other: &Entry) -> Ordering {
        // Larger on screen first; ties go to the earlier node so the result
        // does not depend on heap internals.
        self.pixels.total_cmp(&other.pixels).then(other.node.cmp(&self.node))
    }
}

/// Fill `out` with the nodes to draw: those inside the view whose cube covers
/// at least `min_px` pixels, most prominent first, a parent always before its
/// children, stopping before the points drawn would pass `budget`.
pub fn select(tree: &Octree, view: &LodView, budget: u64, min_px: f32, out: &mut Vec<u32>) {
    out.clear();
    let Some(root) = tree.nodes.first() else {
        return;
    };
    let frustum = Frustum::new(&view.view_proj);
    if !frustum.touches_cube(root.min, root.size) {
        return;
    }
    let mut heap = BinaryHeap::new();
    heap.push(Entry { pixels: f32::INFINITY, node: 0 });
    let mut used = 0u64;
    while let Some(Entry { node, .. }) = heap.pop() {
        let Some(n) = tree.nodes.get(node as usize) else {
            continue;
        };
        if used + u64::from(n.count) > budget {
            break;
        }
        used += u64::from(n.count);
        out.push(node);
        for &child in &n.children {
            if child == NONE {
                continue;
            }
            let Some(c) = tree.nodes.get(child as usize) else {
                continue;
            };
            if !frustum.touches_cube(c.min, c.size) {
                continue;
            }
            let pixels = view.pixels(c.min, c.size);
            if pixels >= min_px {
                heap.push(Entry { pixels, node: child });
            }
        }
    }
}
