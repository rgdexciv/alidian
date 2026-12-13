//! Painting classes onto points: the brush, the lasso and the box, a stroke
//! from press to release, the points it takes (optionally only ground, or
//! only what stands on it), and the colours of the Label colour mode.

use super::Geometry;
use crate::color::Mode;
use crate::draw::tools::ToolKind;
use crate::session::{split_key, Session};
use glam::{DVec2, DVec3, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Which points a stroke may take, by their height over the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroundMode {
    #[default]
    Any,
    /// Only points within `ON_GROUND` of the ground.
    Only,
    /// Only points standing higher than that.
    Skip,
}

/// Points this close to the ground are ground, in metres.
pub const ON_GROUND: f64 = 0.2;

/// A press-and-drag with a painting tool, as screen places and the world
/// places under them.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub view: usize,
    pub kind: ToolKind,
    pub screen: Vec<(f32, f32)>,
    pub world: Vec<DVec3>,
}

/// Distance from a point to a path of screen places.
fn to_path(p: DVec2, path: &[DVec2]) -> f64 {
    match path {
        [] => f64::INFINITY,
        [only] => (p - *only).length(),
        _ => path
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let d = b - a;
                let t = if d.length_squared() > 0.0 { ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
                (a + d * t - p).length()
            })
            .fold(f64::INFINITY, f64::min),
    }
}

fn inside_loop(p: DVec2, ring: &[DVec2]) -> bool {
    let n = ring.len();
    let mut within = false;
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            within = !within;
        }
    }
    within
}

impl Session {
    /// The key a scan's painted classes are kept under, and its point count:
    /// a recording's frame by the recording and frame, a file by its name
    /// and count.
    pub fn scan_key(&self, scene: u32) -> Option<(String, usize)> {
        let s = self.scene(scene)?;
        let total = s.tree.total as usize;
        if let Some(rec) = &self.recording {
            if let Some((frame, _)) = rec.open.iter().find(|(_, id)| **id == scene) {
                return Some((format!("{}#{frame}", rec.name), total));
            }
        }
        Some((format!("{}|{}", s.name, s.tree.total), total))
    }

    /// The label painted on a point of a scene, by the point's place in its scan.
    pub fn painted_class(&self, scene: u32, index: u32) -> Option<String> {
        let (scan, _) = self.scan_key(scene)?;
        let painted = self.drawing.objects.painted();
        painted.label_of(painted.get(&scan, index)).map(str::to_string)
    }

    /// A press with a painting tool in hand starts a stroke. False when none is in hand.
    pub(crate) fn paint_start(&mut self, view: usize, x: f32, y: f32) -> bool {
        let Some(kind) = self.drawing.tool.filter(|k| k.paints()) else {
            return false;
        };
        self.labels.stroke = Some(Stroke { view, kind, screen: Vec::new(), world: Vec::new() });
        self.paint_move(x, y);
        true
    }

    /// The pointer moved during a stroke.
    pub(crate) fn paint_move(&mut self, x: f32, y: f32) {
        let Some(view) = self.labels.stroke.as_ref().map(|s| s.view) else {
            return;
        };
        let under = self.snap(view, x, y, None).map(|s| s.point);
        if let Some(stroke) = self.labels.stroke.as_mut() {
            if stroke.screen.last() != Some(&(x, y)) && stroke.screen.len() < 4096 {
                stroke.screen.push((x, y));
                stroke.world.extend(under);
            }
        }
    }

    /// The stroke ends: the points it took get the picked label (none
    /// clears them), as one step.
    pub(crate) fn paint_end(&mut self) {
        let Some(stroke) = self.labels.stroke.take() else {
            return;
        };
        let label = self.labels.picked.get(&Geometry::Points).cloned();
        let name = match label.as_deref().and_then(|id| self.labels.taxonomy.find(id)) {
            Some(c) => format!("Paint {}", c.name),
            None => "Clear painted points".to_string(),
        };
        let taken = self.stroke_points(&stroke);
        let mut by_scene: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (scene, index, _) in &taken {
            by_scene.entry(*scene).or_default().push(*index);
        }
        let mut parts = Vec::new();
        for (scene, mut indices) in by_scene {
            indices.sort_unstable();
            indices.dedup();
            if let Some((scan, total)) = self.scan_key(scene) {
                parts.push((scan, total, indices));
            }
        }
        let code = match &label {
            Some(id) => match self.drawing.objects.painted.code_of(id) {
                Some(code) => code,
                None => {
                    self.say("Only 255 labels can be painted in one project.");
                    return;
                }
            },
            None => 0,
        };
        let at = self.now();
        let d = &mut self.drawing;
        if !d.history.apply_points(&mut d.objects, &name, at, code, parts) {
            self.say("No points were under that stroke.");
        }
        self.touch_all(&["draw", "labels"]);
    }

    /// The loaded points a stroke takes: scene, place in the scan, and where
    /// they are, after the ground choice.
    fn stroke_points(&self, stroke: &Stroke) -> Vec<(u32, u32, DVec3)> {
        let Some(port) = self.viewports().get(stroke.view) else {
            return Vec::new();
        };
        let r = port.rect;
        let aspect = r[2] / r[3].max(1.0);
        let path: Vec<DVec2> = stroke.screen.iter().map(|(x, y)| DVec2::new(f64::from(*x), f64::from(*y))).collect();
        let Some(first) = path.first().copied() else {
            return Vec::new();
        };
        let last = path.last().copied().unwrap_or(first);
        let reach = f64::from(self.labels.brush_px);
        let (lo, hi) = match stroke.kind {
            ToolKind::Rect => (first.min(last), first.max(last)),
            _ => path.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p))),
        };
        let pad = if stroke.kind == ToolKind::Brush { reach } else { 0.0 };
        let (lo, hi) = (lo - DVec2::splat(pad), hi + DVec2::splat(pad));
        let takes = |p: DVec2| -> bool {
            if p.x < lo.x || p.y < lo.y || p.x > hi.x || p.y > hi.y {
                return false;
            }
            match stroke.kind {
                ToolKind::Brush => to_path(p, &path) <= reach,
                ToolKind::Lasso => path.len() >= 3 && inside_loop(p, &path),
                _ => true,
            }
        };
        let mut out = Vec::new();
        for &key in &port.draw {
            let (scene_id, _) = split_key(key);
            let (Some(held), Some(scene)) = (self.node(key), self.scene(scene_id)) else {
                continue;
            };
            let o = scene.tree.origin;
            for (i, p) in held.points.pos.iter().enumerate() {
                let w = [o[0] + f64::from(p[0]), o[1] + f64::from(p[1]), o[2] + f64::from(p[2])];
                let local: Vec3 = self.to_local(w);
                let Some((u, v)) = port.camera.project(local, aspect) else {
                    continue;
                };
                let at = DVec2::new(f64::from(r[0] + u * r[2]), f64::from(r[1] + v * r[3]));
                if takes(at) && self.clip_shows(w) {
                    if let Some(&index) = held.points.index.get(i) {
                        out.push((scene_id, index, DVec3::from(w)));
                    }
                }
            }
        }
        if self.labels.ground_mode != GroundMode::Any && !out.is_empty() {
            let grounds = self.grounds_at(&out.iter().map(|(_, _, w)| w.truncate()).collect::<Vec<_>>());
            let only = self.labels.ground_mode == GroundMode::Only;
            out = out.into_iter().zip(grounds).filter(|((_, _, w), g)| g.map_or(!only, |g| ((w.z - g) <= ON_GROUND) == only)).map(|(p, _)| p).collect();
        }
        out
    }

    /// Whether the Label colour mode's colours have changed since `rev`
    /// was given: a number that changes whenever they do.
    pub fn label_paint_rev(&self) -> u64 {
        if self.color_mode() != Mode::Label {
            return 0;
        }
        (self.drawing.objects.painted.rev << 24) ^ u64::from(self.revision("labels")) ^ 1
    }

    /// The colours a node's points are drawn in under the Label colour mode:
    /// painted points in their label's colour, the rest in their own (grey
    /// for a cloud without colour). `None` in other modes.
    pub fn label_rgba(&self, key: u32, own: &[[u8; 4]]) -> Option<Vec<[u8; 4]>> {
        if self.color_mode() != Mode::Label {
            return None;
        }
        let (scene, _) = split_key(key);
        let (scan, _) = self.scan_key(scene)?;
        let held = self.node(key)?;
        let painted = self.drawing.objects.painted();
        let colours: Vec<[u8; 4]> = painted.codes.iter().map(|id| self.labels.taxonomy.find(id).map_or([255, 255, 255, 255], |c| [c.color[0], c.color[1], c.color[2], 255])).collect();
        let plain = held.points.rgb.is_empty();
        let list = painted.scans.get(&scan);
        Some(
            held.points
                .index
                .iter()
                .zip(own)
                .map(|(i, c)| match list.and_then(|l| l.get(*i as usize)).copied().unwrap_or(0) {
                    0 if plain => [150, 154, 160, 255],
                    0 => *c,
                    code => colours.get(usize::from(code) - 1).copied().unwrap_or(*c),
                })
                .collect(),
        )
    }
}
