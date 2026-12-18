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

/// A node of one of several trees, waiting to be considered.
struct Shared {
    pixels: f32,
    tree: u32,
    node: u32,
}

impl PartialEq for Shared {
    fn eq(&self, other: &Shared) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Shared {}

impl PartialOrd for Shared {
    fn partial_cmp(&self, other: &Shared) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Shared {
    fn cmp(&self, other: &Shared) -> Ordering {
        self.pixels.total_cmp(&other.pixels).then(other.tree.cmp(&self.tree)).then(other.node.cmp(&self.node))
    }
}

/// Like `select`, for several trees drawn together: one budget shared by
/// all of them, the most prominent nodes first whichever tree they belong
/// to, and every tree's root in view always, so no tree drops out of the
/// picture. A node too big for what is left is passed over and smaller
/// ones still considered. `out[i]` receives the nodes of `trees[i]`, each
/// parent before its children.
pub fn select_many(trees: &[(&Octree, &LodView)], budget: u64, min_px: f32, out: &mut [Vec<u32>]) {
    for o in out.iter_mut() {
        o.clear();
    }
    let frustums: Vec<Frustum> = trees.iter().map(|(_, view)| Frustum::new(&view.view_proj)).collect();
    let mut heap = BinaryHeap::new();
    let mut used = 0u64;
    let take = |t: usize, node: u32, used: &mut u64, heap: &mut BinaryHeap<Shared>, out: &mut [Vec<u32>]| {
        let (tree, view) = trees[t];
        let Some(n) = tree.nodes.get(node as usize) else {
            return;
        };
        *used += u64::from(n.count);
        if let Some(list) = out.get_mut(t) {
            list.push(node);
        }
        for &child in &n.children {
            let Some(c) = tree.nodes.get(child as usize).filter(|_| child != NONE) else {
                continue;
            };
            if !frustums[t].touches_cube(c.min, c.size) {
                continue;
            }
            let pixels = view.pixels(c.min, c.size);
            if pixels >= min_px {
                heap.push(Shared { pixels, tree: t as u32, node: child });
            }
        }
    };
    for (t, (tree, _)) in trees.iter().enumerate() {
        if let Some(root) = tree.nodes.first() {
            if frustums[t].touches_cube(root.min, root.size) {
                take(t, 0, &mut used, &mut heap, out);
            }
        }
    }
    while let Some(Shared { tree: t, node, .. }) = heap.pop() {
        let Some(n) = trees[t as usize].0.nodes.get(node as usize) else {
            continue;
        };
        if used + u64::from(n.count) > budget {
            continue;
        }
        take(t as usize, node, &mut used, &mut heap, out);
    }
}
