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

/// The screen pixels a brush or lasso stroke takes, over one view: built
/// once a stroke, so each point costs one lookup however long the stroke.
struct Mask {
    x0: f64,
    y0: f64,
    w: usize,
    h: usize,
    on: Vec<bool>,
}

impl Mask {
    fn new(rect: [f32; 4]) -> Mask {
        let (x0, y0) = (f64::from(rect[0]).floor(), f64::from(rect[1]).floor());
        let w = (f64::from(rect[2]).ceil() as usize + 2).clamp(1, 16_384);
        let h = (f64::from(rect[3]).ceil() as usize + 2).clamp(1, 16_384);
        Mask { x0, y0, w, h, on: vec![false; w * h] }
    }

    fn has(&self, p: DVec2) -> bool {
        let (x, y) = ((p.x - self.x0).floor(), (p.y - self.y0).floor());
        x >= 0.0 && y >= 0.0 && (x as usize) < self.w && (y as usize) < self.h && self.on.get(y as usize * self.w + x as usize).copied().unwrap_or(false)
    }

    /// Take the pixels of row `y` whose middles lie from `a` to `b`.
    fn span(&mut self, y: i64, a: f64, b: f64) {
        if y < 0 || y as usize >= self.h || !(a <= b) {
            return;
        }
        let from = (a - self.x0 - 0.5).ceil().max(0.0);
        let to = (b - self.x0 - 0.5).floor().min(self.w as f64 - 1.0);
        if from > to {
            return;
        }
        let row = y as usize * self.w;
        if let Some(cells) = self.on.get_mut(row + from as usize..=row + to as usize) {
            cells.fill(true);
        }
    }

    fn disc(&mut self, c: DVec2, r: f64) {
        let top = (c.y - r - self.y0 - 0.5).ceil() as i64;
        let bottom = (c.y + r - self.y0 - 0.5).floor() as i64;
        for y in top.max(0)..=bottom.min(self.h as i64 - 1) {
            let dy = self.y0 + y as f64 + 0.5 - c.y;
            let half = (r * r - dy * dy).max(0.0).sqrt();
            self.span(y, c.x - half, c.x + half);
        }
    }

    /// Everything within `r` of a path: discs along it, a little apart.
    fn path(&mut self, path: &[DVec2], r: f64) {
        let gap = (r / 2.0).max(0.5);
        if let [only] = path {
            self.disc(*only, r);
        }
        for w in path.windows(2) {
            let (a, b) = (w[0], w[1]);
            let steps = ((b - a).length() / gap).ceil().min(100_000.0) as usize;
            for k in 0..=steps {
                self.disc(a.lerp(b, if steps == 0 { 0.0 } else { k as f64 / steps as f64 }), r);
            }
        }
    }

    /// Everything inside a closed loop (even-odd), row by row.
    fn ring(&mut self, ring: &[DVec2]) {
        let n = ring.len();
        if n < 3 {
            return;
        }
        let (lo, hi) = ring.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p.y), hi.max(p.y)));
        let mut xs: Vec<f64> = Vec::new();
        for y in ((lo - self.y0 - 0.5).floor() as i64).max(0)..=((hi - self.y0 - 0.5).ceil() as i64).min(self.h as i64 - 1) {
            let yc = self.y0 + y as f64 + 0.5;
            xs.clear();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + n - 1) % n]);
                if (a.y > yc) != (b.y > yc) {
                    xs.push(a.x + (yc - a.y) * (b.x - a.x) / (b.y - a.y));
                }
            }
            xs.sort_by(f64::total_cmp);
            for pair in xs.chunks_exact(2) {
                self.span(y, pair[0], pair[1]);
            }
        }
    }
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
        self.record_stroke();
        let label = self.labels.picked.get(&Geometry::Points).cloned();
        let name = match label.as_deref().and_then(|id| self.labels.taxonomy.find(id)) {
            Some(c) => format!("Paint {}", c.name),
            None => "Clear painted points".to_string(),
        };
        let (taken, left) = self.stroke_points(&stroke);
        let under = taken.len();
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
        let changed = match self.step_points(&name, code, parts) {
            Ok(n) => n,
            Err(why) => {
                self.say(&why);
                self.touch_all(&["draw", "labels"]);
                return;
            }
        };
        let class = label.as_deref().and_then(|id| self.labels.taxonomy.find(id)).map(|c| c.name.clone());
        let points = |n: usize| if n == 1 { "1 point".to_string() } else { format!("{n} points") };
        let left = match left {
            0 => String::new(),
            1 => " 1 part under the stroke is not loaded at this zoom and was left: zoom in and paint again to reach it.".into(),
            n => format!(" {n} parts under the stroke are not loaded at this zoom and were left: zoom in and paint again to reach them."),
        };
        let mut said = match (&class, changed) {
            (None, 0) => "Pick a label to paint with: 1 to 9, or the Labels panel. With no label, a stroke clears painted points.".to_string(),
            (None, n) => format!("Cleared {}.{left}", points(n)),
            (Some(_), 0) if under == 0 => format!("No points were under that stroke.{left}"),
            (Some(name), 0) => format!("Those points are already {name}.{left}"),
            (Some(name), n) => format!("Painted {} {name}.{left}", points(n)),
        };
        // What is painted is only seen in the Painted labels colours.
        if changed > 0 && class.is_some() && self.color_mode() != Mode::Label && self.mode_available(Mode::Label) {
            self.set_mode(Mode::Label);
            said.push_str(" Showing painted labels.");
        }
        self.say(&said);
        self.touch_all(&["draw", "labels"]);
    }

    /// The loaded points a stroke takes (scene, place in the scan, and where
    /// they are, after the ground choice), from every loaded part of the
    /// shown scenes, drawn or not; and how many parts under the stroke are
    /// not loaded, whose points it could not reach.
    fn stroke_points(&self, stroke: &Stroke) -> (Vec<(u32, u32, DVec3)>, usize) {
        let Some(port) = self.viewports().get(stroke.view) else {
            return (Vec::new(), 0);
        };
        let r = port.rect;
        let aspect = r[2] / r[3].max(1.0);
        let path: Vec<DVec2> = stroke.screen.iter().map(|(x, y)| DVec2::new(f64::from(*x), f64::from(*y))).collect();
        let Some(first) = path.first().copied() else {
            return (Vec::new(), 0);
        };
        let last = path.last().copied().unwrap_or(first);
        let reach = f64::from(self.labels.brush_px);
        let (lo, hi) = match stroke.kind {
            ToolKind::Rect => (first.min(last), first.max(last)),
            _ => path.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p))),
        };
        let pad = if stroke.kind == ToolKind::Brush { reach } else { 0.0 };
        let (lo, hi) = (lo - DVec2::splat(pad), hi + DVec2::splat(pad));
        let mask = match stroke.kind {
            ToolKind::Brush => {
                let mut m = Mask::new(r);
                m.path(&path, reach);
                Some(m)
            }
            ToolKind::Lasso => {
                let mut m = Mask::new(r);
                m.ring(&path);
                Some(m)
            }
            _ => None,
        };
        let takes = |p: DVec2| -> bool { p.x >= lo.x && p.y >= lo.y && p.x <= hi.x && p.y <= hi.y && mask.as_ref().is_none_or(|m| m.has(p)) };
        // A part's cube on the screen; `None` when a corner is behind the eye.
        let on_screen = |o: [f64; 3], node: &crate::octree::Node| -> Option<(DVec2, DVec2)> {
            let mut box_lo = DVec2::splat(f64::MAX);
            let mut box_hi = DVec2::splat(f64::MIN);
            for k in 0..8u8 {
                let corner = [0, 1, 2].map(|a| o[a] + f64::from(node.min[a]) + if k >> a & 1 == 1 { f64::from(node.size) } else { 0.0 });
                let (u, v) = port.camera.project(self.to_local(corner), aspect)?;
                let at = DVec2::new(f64::from(r[0] + u * r[2]), f64::from(r[1] + v * r[3]));
                box_lo = box_lo.min(at);
                box_hi = box_hi.max(at);
            }
            Some((box_lo, box_hi))
        };
        let misses = |b: Option<(DVec2, DVec2)>| b.is_some_and(|(a, z)| z.x < lo.x || z.y < lo.y || a.x > hi.x || a.y > hi.y);
        let shown = self.recording.as_ref().map(|rec| rec.shown_scenes());
        let mut out = Vec::new();
        let mut left = 0;
        for (scene_id, scene) in self.scenes() {
            if shown.as_ref().is_some_and(|s| !s.contains(&scene_id)) {
                continue;
            }
            let o = scene.tree.origin;
            for (node_id, node) in scene.tree.nodes.iter().enumerate() {
                let key = crate::session::key_of(scene_id, node_id as u32);
                let held = self.node(key);
                if node.count == 0 || misses(on_screen(o, node)) {
                    continue;
                }
                let Some(held) = held else {
                    if on_screen(o, node).is_some() {
                        left += 1;
                    }
                    continue;
                };
                for (i, p) in held.points.pos.iter().enumerate() {
                let w = [o[0] + f64::from(p[0]), o[1] + f64::from(p[1]), o[2] + f64::from(p[2])];
                let local: Vec3 = self.to_local(w);
                let Some((u, v)) = port.camera.project(local, aspect) else {
                    continue;
                };
                let at = DVec2::new(f64::from(r[0] + u * r[2]), f64::from(r[1] + v * r[3]));
                if takes(at) && self.clip_shows(w) && self.place_in_scope(w) {
                    if let Some(&index) = held.points.index.get(i) {
                        out.push((scene_id, index, DVec3::from(w)));
                    }
                }
                }
            }
        }
        if self.labels.ground_mode != GroundMode::Any && !out.is_empty() {
            let (a, b) = out.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(a, b), (_, _, w)| (a.min(w.truncate()), b.max(w.truncate())));
            let grid = self.ground_grid(a, b);
            let only = self.labels.ground_mode == GroundMode::Only;
            out.retain(|(_, _, w)| grid.at(w.truncate()).map_or(!only, |g| ((w.z - g) <= ON_GROUND) == only));
        }
        (out, left)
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
