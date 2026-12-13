//! Finding the point of the cloud under the pointer.

use crate::session::{split_key, Session};
use glam::Vec3;

/// How close to the pointer a point must be drawn to be picked, in pixels.
pub const RADIUS_PX: f32 = 7.0;

/// A point of a cloud.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Where it is in the world.
    pub world: [f64; 3],
    /// Where it is in the session's own coordinates, which cameras use.
    pub local: Vec3,
    pub scene: u32,
    pub node: u32,
    /// Its place inside the node.
    pub point: u32,
    /// Its place in the file it came from.
    pub index: u32,
}

/// The point drawn in view `view` nearest the front under canvas position
/// `x`, `y`, looking no further than `radius_px` from it. Only points that
/// are loaded and drawn can be picked. Among points at about the same
/// depth, the one closest to the pointer wins.
pub fn pick(session: &Session, view: usize, x: f32, y: f32, radius_px: f32) -> Option<Hit> {
    if !(x.is_finite() && y.is_finite() && radius_px > 0.0) {
        return None;
    }
    let port = session.viewports().get(view)?;
    let rect = port.rect;
    if x < rect[0] || y < rect[1] || x >= rect[0] + rect[2] || y >= rect[1] + rect[3] {
        return None;
    }
    let camera = &port.camera;
    let (origin, dir) = camera.ray((x - rect[0]) / rect[2], (y - rect[1]) / rect[3], rect[2] / rect[3].max(1.0));
    let ortho = camera.ortho;
    // How far from the ray a point may be, per unit of depth (or flat out).
    let reach = radius_px / camera.px_per_unit(rect[3]).max(1e-9);
    // Depths closer together than this count as the same surface.
    let layer = |depth: f32| if ortho { camera.dist * 0.02 } else { depth.abs() * 0.02 };

    // (depth, distance from the ray as a share of what is allowed, hit)
    let mut best: Option<(f32, f32, Hit)> = None;
    for &key in &port.draw {
        let (scene_id, node_id) = split_key(key);
        let Some(held) = session.node(key) else {
            continue;
        };
        let Some(scene) = session.scene(scene_id) else {
            continue;
        };
        let Some(node) = scene.tree.nodes.get(node_id as usize) else {
            continue;
        };
        let shift = Vec3::from(held.shift);

        // Skip nodes whose cube the ray does not come near.
        let to_centre = Vec3::from(node.min) + Vec3::splat(node.size * 0.5) + shift - origin;
        let along = to_centre.dot(dir);
        let ball = node.size * 0.867;
        if !ortho && along + ball <= 0.0 {
            continue;
        }
        let allowed = if ortho { reach } else { reach * (along + ball).max(0.0) };
        if (to_centre - dir * along).length() > ball + allowed {
            continue;
        }

        for (i, p) in held.points.pos.iter().enumerate() {
            let v = Vec3::from(*p) + shift - origin;
            let depth = v.dot(dir);
            if !ortho && depth <= 1e-6 {
                continue;
            }
            let allowed = if ortho { reach } else { reach * depth };
            let off = (v - dir * depth).length();
            if off > allowed {
                continue;
            }
            let share = off / allowed.max(1e-12);
            let better = match &best {
                None => true,
                Some((d, s, _)) => depth < d - layer(*d) || (depth <= d + layer(*d) && share < *s),
            };
            if better {
                let world = [0, 1, 2].map(|k| scene.tree.origin[k] + f64::from(p[k]));
                // What a clip hides cannot be picked.
                if !session.clip_shows(world) {
                    continue;
                }
                let hit = Hit { world, local: Vec3::from(*p) + shift, scene: scene_id, node: node_id, point: i as u32, index: held.points.index.get(i).copied().unwrap_or(0) };
                best = Some((depth, share, hit));
            }
        }
    }
    best.map(|(_, _, hit)| hit)
}
