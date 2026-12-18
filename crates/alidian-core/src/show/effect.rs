//! Effects drawn over the cloud: a shape tracing itself in, pulsing, or
//! fading out. Each is lines along paths, drawn with the measuring pen so
//! they keep their width on screen at any distance.

use super::smooth;
use crate::draw::geom::{cuboid_corners, triangulate};
use crate::draw::{ObjectId, Shape};
use crate::measure::{Kind, Pen};
use glam::{DVec2, DVec3, Vec3};

/// How an effect looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// Traces itself in, then pulses once.
    Draw,
    /// Glows and lets go.
    Pulse,
    /// Fades and shrinks away.
    Ghost,
}

/// A path drawn between two moments of the trace, 0 to 1.
#[derive(Clone, Debug)]
pub(crate) struct Stroke {
    path: Vec<DVec3>,
    from: f32,
    to: f32,
}

/// The colour measurements are drawn in.
const MEASURE: [u8; 4] = [240, 196, 80, 255];
/// Where a polygon's fill starts to show, in its trace.
const FILL_FROM: f32 = 0.85;

#[derive(Clone, Debug)]
pub(crate) struct Effect {
    pub start: f64,
    pub draw_ms: f64,
    pub pulse_ms: f64,
    pub look: Look,
    strokes: Vec<Stroke>,
    fill: Vec<[DVec3; 3]>,
    rgba: [u8; 4],
    fill_rgba: [u8; 4],
    /// The object kept out of sight until its trace ends.
    pub hides: Option<ObjectId>,
    /// The agent's pointer it belongs to.
    pub cursor: usize,
    middle: DVec3,
}

/// The paths of a shape, each with the part of the trace it is drawn in,
/// and a polygon's fill.
fn strokes_of(shape: &Shape) -> (Vec<Stroke>, Vec<[DVec3; 3]>) {
    let at = |p: &[f64; 3]| DVec3::from(*p);
    match shape {
        Shape::Polyline { points } => (vec![Stroke { path: points.iter().map(at).collect(), from: 0.0, to: 1.0 }], Vec::new()),
        Shape::Polygon { points } => {
            let mut path: Vec<DVec3> = points.iter().map(at).collect();
            if let Some(first) = path.first().copied() {
                path.push(first);
            }
            let plan: Vec<DVec2> = points.iter().map(|p| DVec2::new(p[0], p[1])).collect();
            let fill = triangulate(&plan).into_iter().filter_map(|[a, b, c]| Some([at(points.get(a)?), at(points.get(b)?), at(points.get(c)?)])).collect();
            (vec![Stroke { path, from: 0.0, to: FILL_FROM }], fill)
        }
        Shape::Cuboid { center, size, yaw } => {
            let c = cuboid_corners(DVec3::from(*center), DVec3::from(*size), *yaw);
            let mut out = vec![Stroke { path: vec![c[0], c[1], c[2], c[3], c[0]], from: 0.0, to: 0.4 }];
            for i in 0..4 {
                out.push(Stroke { path: vec![c[i], c[i + 4]], from: 0.4, to: 0.65 });
            }
            out.push(Stroke { path: vec![c[4], c[5], c[6], c[7], c[4]], from: 0.65, to: 1.0 });
            let middle = DVec3::from(*center);
            out.push(Stroke { path: vec![middle, middle + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * (size[0] / 2.0)], from: 0.8, to: 1.0 });
            (out, Vec::new())
        }
    }
}

fn length(path: &[DVec3]) -> f64 {
    path.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

/// A colour made lighter, `k` of the way to white.
fn lighter(c: [u8; 4], k: f32) -> [u8; 4] {
    let up = |v: u8| (f32::from(v) + (255.0 - f32::from(v)) * k) as u8;
    [up(c[0]), up(c[1]), up(c[2]), c[3]]
}

fn alpha(c: [u8; 4], a: f32) -> [u8; 4] {
    [c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0) as u8]
}

impl Effect {
    fn new(shape: &Shape, look: Look, draw_ms: f64, pulse_ms: f64, rgba: [u8; 4], fill_rgba: [u8; 4], hides: Option<ObjectId>, cursor: usize) -> Effect {
        let (strokes, fill) = strokes_of(shape);
        let all: Vec<DVec3> = strokes.iter().flat_map(|s| s.path.iter().copied()).collect();
        let middle = all.iter().fold(DVec3::ZERO, |a, p| a + *p) / all.len().max(1) as f64;
        Effect { start: 0.0, draw_ms, pulse_ms, look, strokes, fill, rgba, fill_rgba, hides, cursor, middle }
    }

    /// A shape made: it traces itself in, then pulses. Many made at once trace together and do not pulse.
    pub fn draw(shape: &Shape, rgba: [u8; 4], fill_rgba: [u8; 4], hides: Option<ObjectId>, cursor: usize, bulk: bool) -> Effect {
        let sides = strokes_of(shape).0.iter().map(|s| s.path.len().saturating_sub(1)).sum::<usize>() as f64;
        let draw_ms = match (bulk, shape) {
            (true, _) => 900.0,
            (false, Shape::Cuboid { .. }) => 700.0,
            (false, _) => (350.0 + 45.0 * sides).clamp(350.0, 900.0),
        };
        Effect::new(shape, Look::Draw, draw_ms, if bulk { 0.0 } else { 480.0 }, rgba, fill_rgba, hides, cursor)
    }

    /// A shape changed (or a step located): it glows once.
    pub fn pulse(shape: &Shape, rgba: [u8; 4], cursor: usize) -> Effect {
        Effect::new(shape, Look::Pulse, 0.0, 600.0, rgba, [0; 4], None, cursor)
    }

    /// A shape gone, or as it was before a change: it fades away, `red` when removed.
    pub fn ghost(shape: &Shape, rgba: [u8; 4], cursor: usize, red: bool) -> Effect {
        let colour = if red { [255, 96, 96, rgba[3]] } else { rgba };
        Effect::new(shape, Look::Ghost, 0.0, 520.0, colour, [0; 4], None, cursor)
    }

    /// The shape a measurement is drawn as.
    pub fn measure_shape(kind: Kind, points: &[[f64; 3]]) -> Shape {
        match kind {
            Kind::Area if points.len() >= 3 => Shape::Polygon { points: points.to_vec() },
            _ => Shape::Polyline { points: points.to_vec() },
        }
    }

    /// A measurement made: it traces itself in.
    pub fn measure(kind: Kind, points: &[[f64; 3]], cursor: usize, bulk: bool) -> Effect {
        Effect::draw(&Effect::measure_shape(kind, points), MEASURE, [MEASURE[0], MEASURE[1], MEASURE[2], 36], None, cursor, bulk)
    }

    /// How many line pieces it draws.
    pub fn pieces(&self) -> usize {
        self.strokes.iter().map(|s| s.path.len().saturating_sub(1)).sum::<usize>() * 2 + self.fill.len()
    }

    pub fn end(&self) -> f64 {
        self.start + self.draw_ms + self.pulse_ms
    }

    /// Still tracing itself in (or waiting to): what it shows is kept out of sight.
    pub fn drawing(&self, now: f64) -> bool {
        self.look == Look::Draw && now < self.start + self.draw_ms
    }

    fn progress(&self, now: f64) -> f32 {
        smooth((now - self.start) / self.draw_ms.max(1.0)) as f32
    }

    /// Where the trace has got to, while it traces.
    pub fn tip(&self, now: f64) -> Option<DVec3> {
        if self.look != Look::Draw || now < self.start || now >= self.start + self.draw_ms {
            return None;
        }
        let p = self.progress(now);
        // The first path still being drawn: a box's top edge, not its heading tick.
        self.strokes.iter().find(|s| p > s.from && p < s.to).and_then(|s| {
            let q = (p - s.from) / (s.to - s.from).max(1e-6);
            along(&s.path, q).map(|(_, tip)| tip)
        })
    }

    /// Draw it as it is at `now`; `local` turns world places into the session's.
    pub fn paint(&self, pen: &mut Pen, now: f64, local: &dyn Fn(DVec3) -> Vec3, motion: bool) {
        if now < self.start || now >= self.end() {
            return;
        }
        let t = now - self.start;
        match self.look {
            Look::Draw if motion && t < self.draw_ms => self.trace(pen, self.progress(now), local),
            Look::Draw | Look::Pulse => {
                // Without motion the whole effect is one glow.
                let (from, span) = if motion { (self.draw_ms, self.pulse_ms) } else { (0.0, self.draw_ms + self.pulse_ms) };
                let u = ((t - from) / span.max(1.0)).clamp(0.0, 1.0) as f32;
                self.glow(pen, u, local, motion);
            }
            Look::Ghost => {
                let u = (t / self.pulse_ms.max(1.0)).clamp(0.0, 1.0) as f32;
                let scale = if motion { 1.0 - 0.12 * u } else { 1.0 };
                let colour = alpha(self.rgba, f32::from(self.rgba[3]) / 255.0 * (1.0 - u).powf(1.5));
                for s in &self.strokes {
                    let path: Vec<Vec3> = s.path.iter().map(|p| local(self.middle + (*p - self.middle) * f64::from(scale))).collect();
                    for w in path.windows(2) {
                        pen.segment_px(w[0], w[1], colour, 1.4);
                    }
                }
            }
        }
    }

    /// Part of the way through its trace: what is drawn so far, a bright head where it is drawing.
    fn trace(&self, pen: &mut Pen, p: f32, local: &dyn Fn(DVec3) -> Vec3) {
        let glow = alpha(self.rgba, 0.28);
        let head = lighter(self.rgba, 0.75);
        if p > FILL_FROM && !self.fill.is_empty() {
            let k = (p - FILL_FROM) / (1.0 - FILL_FROM);
            let fill = alpha(self.fill_rgba, f32::from(self.fill_rgba[3]) / 255.0 * k);
            for tri in &self.fill {
                pen.fill(tri.map(|c| local(c)), fill);
            }
        }
        for s in &self.strokes {
            if p <= s.from {
                continue;
            }
            let q = ((p - s.from) / (s.to - s.from).max(1e-6)).min(1.0);
            let Some((upto, tip)) = along(&s.path, q) else {
                continue;
            };
            let mut path: Vec<Vec3> = s.path[..upto].iter().map(|c| local(*c)).collect();
            path.push(local(tip));
            for w in path.windows(2) {
                pen.segment_px(w[0], w[1], glow, 4.0);
                pen.segment_px(w[0], w[1], self.rgba, 1.5);
            }
            if q < 1.0 {
                let at = local(tip);
                pen.dot(at, alpha(self.rgba, 0.35), 9.0);
                pen.dot(at, head, 3.5);
            }
        }
    }

    /// The whole shape glowing, `u` of the way to letting go, with a halo spreading out.
    fn glow(&self, pen: &mut Pen, u: f32, local: &dyn Fn(DVec3) -> Vec3, motion: bool) {
        let fade = 1.0 - u;
        let bright = lighter(self.rgba, 0.35);
        let halo = if motion { 1.0 + 0.08 * f64::from(u) } else { 1.0 };
        for s in &self.strokes {
            let path: Vec<Vec3> = s.path.iter().map(|c| local(*c)).collect();
            for w in path.windows(2) {
                pen.segment_px(w[0], w[1], alpha(bright, 0.3 * fade), 1.5 + 5.0 * fade);
                pen.segment_px(w[0], w[1], alpha(bright, 0.85 * fade), 1.6);
            }
            if motion {
                let wide: Vec<Vec3> = s.path.iter().map(|c| local(self.middle + (*c - self.middle) * halo)).collect();
                for w in wide.windows(2) {
                    pen.segment_px(w[0], w[1], alpha(bright, 0.45 * fade), 1.1);
                }
            }
        }
    }
}

/// How far along a path `q` (0 to 1) of its length is: how many of its
/// corners lie before that place, and the place.
fn along(path: &[DVec3], q: f32) -> Option<(usize, DVec3)> {
    let first = *path.first()?;
    let total = length(path);
    if total <= 0.0 {
        return Some((1, first));
    }
    let want = total * f64::from(q.clamp(0.0, 1.0));
    let mut gone = 0.0;
    for (i, w) in path.windows(2).enumerate() {
        let len = (w[1] - w[0]).length();
        if gone + len >= want {
            let k = if len > 0.0 { (want - gone) / len } else { 0.0 };
            return Some((i + 1, w[0] + (w[1] - w[0]) * k));
        }
        gone += len;
    }
    Some((path.len(), *path.last()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line() -> Shape {
        Shape::Polyline { points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 10.0, 0.0]] }
    }

    #[test]
    fn a_trace_runs_along_the_path() {
        let path: Vec<DVec3> = vec![DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0), DVec3::new(10.0, 10.0, 0.0)];
        assert_eq!(along(&path, 0.0), Some((1, DVec3::ZERO)));
        assert_eq!(along(&path, 0.25), Some((1, DVec3::new(5.0, 0.0, 0.0))));
        assert_eq!(along(&path, 0.75), Some((2, DVec3::new(10.0, 5.0, 0.0))));
        assert_eq!(along(&path, 1.0), Some((2, DVec3::new(10.0, 10.0, 0.0))));
        assert_eq!(along(&[], 0.5), None);
    }

    #[test]
    fn a_box_traces_its_bottom_then_its_uprights_then_its_top() {
        let e = Effect::draw(&Shape::Cuboid { center: [0.0, 0.0, 1.0], size: [4.0, 2.0, 2.0], yaw: 0.0 }, [1, 2, 3, 255], [0; 4], None, 0, false);
        assert_eq!(e.strokes.len(), 7, "bottom, four uprights, top, heading");
        assert_eq!(e.draw_ms, 700.0);
        // Early on the tip is on the bottom; late, on the top.
        let early = e.tip(e.draw_ms * 0.1).unwrap();
        let late = e.tip(e.draw_ms * 0.92).unwrap();
        assert!(early.z.abs() < 1e-9, "{early}");
        assert!((late.z - 2.0).abs() < 1e-9, "{late}");
        assert!(e.tip(e.draw_ms + 1.0).is_none(), "no tip once traced");
    }

    #[test]
    fn a_shape_is_hidden_until_it_has_traced_itself() {
        let mut e = Effect::draw(&line(), [1, 2, 3, 255], [0; 4], None, 0, false);
        e.start = 100.0;
        assert!(e.drawing(0.0), "waiting to start counts as drawing");
        assert!(e.drawing(100.0 + e.draw_ms - 1.0));
        assert!(!e.drawing(100.0 + e.draw_ms));
        assert_eq!(e.end(), 100.0 + e.draw_ms + 480.0);
        let p = Effect::pulse(&line(), [1, 2, 3, 255], 0);
        assert!(!p.drawing(0.0), "a pulse hides nothing");
    }

    #[test]
    fn many_together_trace_once_without_a_pulse() {
        let e = Effect::draw(&line(), [1, 2, 3, 255], [0; 4], None, 0, true);
        assert_eq!((e.draw_ms, e.pulse_ms), (900.0, 0.0));
    }

    #[test]
    fn effects_draw_geometry_only_while_they_play() {
        let camera = crate::camera::Camera { target: Vec3::ZERO, dist: 30.0, ..Default::default() };
        let mut e = Effect::draw(&line(), [255, 0, 0, 255], [0; 4], None, 0, false);
        e.start = 1000.0;
        let local = |p: DVec3| p.as_vec3();
        let count = |now: f64| {
            let mut pen = Pen::new(&camera, 800.0);
            e.paint(&mut pen, now, &local, true);
            pen.finish().tris.len()
        };
        assert_eq!(count(500.0), 0, "nothing before it starts");
        assert!(count(1000.0 + e.draw_ms * 0.5) > 0, "half traced");
        assert!(count(1000.0 + e.draw_ms + 100.0) > 0, "pulsing");
        assert_eq!(count(e.end() + 1.0), 0, "nothing once done");
        // A polygon's fill shows only near the end of its trace.
        let mut poly = Effect::draw(&Shape::Polygon { points: vec![[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 5.0, 0.0]] }, [0, 255, 0, 255], [0, 255, 0, 60], None, 0, false);
        poly.start = 0.0;
        let fills = |now: f64| {
            let mut pen = Pen::new(&camera, 800.0);
            poly.trace(&mut pen, poly.progress(now), &local);
            pen.finish().tris.iter().filter(|v| v.rgba[1] == 255 && v.rgba[3] < 60).count()
        };
        assert_eq!(fills(poly.draw_ms * 0.3), 0);
        assert!(fills(poly.draw_ms * 0.97) > 0);
    }
}
