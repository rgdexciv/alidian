//! Effects that run through the points themselves: a front spreading from
//! a middle, dimming what it has not reached, glowing where it is. The point
//! shader does the work from a handful of numbers (`PointFx`), so it costs
//! nothing per point on the CPU. Painted points are told apart by a bit of
//! their aux word, set as their parts go to the GPU.

use super::smooth;
use crate::measure::Pen;
use glam::{DVec3, Vec3};

/// The aux bit that marks a point an agent just painted.
pub const FRESH_BIT: u32 = 1 << 31;
/// How long a surface takes to rise into place.
pub const RISE_MS: f64 = 900.0;
/// Painted points the shader is told about one by one; past this, the whole cloud is swept.
pub const MOST_FRESH: usize = 3_000_000;
/// Places so far out they hold every point.
const FAR: f32 = 1.0e30;

/// What the point shader draws this frame, in the session's coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointFx {
    pub on: bool,
    /// Which points it touches: 0 every point in the box, 1 painted points, 2 points of the classes in `mask`.
    pub target: i32,
    pub center: [f32; 3],
    /// How far the front has gone from the middle, and half its width, in metres.
    pub front: f32,
    pub width: f32,
    /// How strongly it shows, 1 down to 0 as it ends.
    pub fade: f32,
    pub glow: [f32; 3],
    /// How far points the front has not reached are pulled toward `ahead_rgb`.
    pub ahead: f32,
    pub ahead_rgb: [f32; 3],
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Classes touched, one bit each.
    pub mask: [u32; 8],
    /// Pixels a point grows by on the front.
    pub grow_px: f32,
}

impl Default for PointFx {
    fn default() -> PointFx {
        PointFx { on: false, target: 0, center: [0.0; 3], front: 0.0, width: 1.0, fade: 0.0, glow: [1.0; 3], ahead: 0.0, ahead_rgb: [0.0; 3], min: [-FAR; 3], max: [FAR; 3], mask: [0; 8], grow_px: 0.0 }
    }
}

/// One bit for each class.
pub(crate) fn mask(classes: &[u8]) -> [u32; 8] {
    let mut out = [0u32; 8];
    for c in classes {
        out[usize::from(*c >> 5)] |= 1 << (c & 31);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    All,
    Fresh,
    Classes([u32; 8]),
}

/// A front running through points.
#[derive(Clone, Debug)]
pub(crate) struct PointRun {
    pub start: f64,
    lo: DVec3,
    hi: DVec3,
    middle: DVec3,
    /// The farthest point from the middle.
    radius: f64,
    travel_ms: f64,
    tail_ms: f64,
    target: Target,
    glow: [u8; 3],
    ahead: f32,
    /// Points ahead fade into the background: the cloud appears as the front passes.
    appear: bool,
    motion: bool,
}

fn reach(middle: DVec3, lo: DVec3, hi: DVec3) -> f64 {
    (0..8).map(|k| (DVec3::new(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z }) - middle).length()).fold(0.0, f64::max)
}

impl PointRun {
    /// A wave over a box, from the middle of its floor.
    #[allow(clippy::too_many_arguments)]
    pub fn sweep(lo: DVec3, hi: DVec3, start: f64, target: Target, glow: [u8; 3], ahead: f32, appear: bool, motion: bool) -> PointRun {
        let middle = DVec3::new((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5, lo.z);
        PointRun { start, lo, hi, middle, radius: reach(middle, lo, hi), travel_ms: 1300.0, tail_ms: 450.0, target, glow, ahead, appear, motion }
    }

    /// A front through points just painted, from their middle.
    pub fn paint(lo: DVec3, hi: DVec3, middle: DVec3, glow: [u8; 3], motion: bool) -> PointRun {
        PointRun { start: 0.0, lo, hi, middle, radius: reach(middle, lo, hi), travel_ms: 900.0, tail_ms: 500.0, target: Target::Fresh, glow, ahead: 0.6, appear: false, motion }
    }

    pub fn end(&self) -> f64 {
        self.start + self.travel_ms + self.tail_ms
    }

    /// Half the width of the front.
    fn width(&self) -> f64 {
        (self.radius * 0.12).max(0.3)
    }

    /// How far the front has gone, 0 to 1 of its travel.
    fn gone(&self, now: f64) -> f64 {
        ((now - self.start) / self.travel_ms).clamp(0.0, 1.0)
    }

    fn fade(&self, now: f64) -> f32 {
        let t = now - self.start;
        if !self.motion {
            return (1.0 - t / (self.travel_ms + self.tail_ms)).clamp(0.0, 1.0) as f32;
        }
        if t <= self.travel_ms {
            1.0
        } else {
            (1.0 - (t - self.travel_ms) / self.tail_ms).clamp(0.0, 1.0) as f32
        }
    }

    /// The shader's numbers at `now`. Before it starts (the view is still on
    /// its way) the front has not left the middle.
    pub fn frame(&self, now: f64, local: &dyn Fn(DVec3) -> Vec3, background: [f32; 3]) -> PointFx {
        let width = self.width();
        let (front, width, ahead) = if self.motion {
            ((self.radius + width) * self.gone(now), width, self.ahead)
        } else {
            // Without motion every point it touches glows at once, then lets go.
            (self.radius * 0.5, self.radius * 2.0 + 1.0, 0.0)
        };
        let (min, max) = match self.target {
            Target::Fresh => ([-FAR; 3], [FAR; 3]),
            _ => {
                let pad = DVec3::splat(0.05);
                (local(self.lo - pad).to_array(), local(self.hi + pad).to_array())
            }
        };
        let (target, mask) = match self.target {
            Target::All => (0, [0; 8]),
            Target::Fresh => (1, [0; 8]),
            Target::Classes(m) => (2, m),
        };
        PointFx {
            on: true,
            target,
            center: local(self.middle).to_array(),
            front: front as f32,
            width: width as f32,
            fade: self.fade(now),
            glow: self.glow.map(|c| f32::from(c) / 255.0),
            ahead,
            ahead_rgb: if self.appear { background } else { [0.32, 0.33, 0.35] },
            min,
            max,
            mask,
            grow_px: if self.motion { 2.5 } else { 0.0 },
        }
    }

    /// A ring on the floor where a wave's front is.
    pub fn ring(&self, pen: &mut Pen, now: f64, local: &dyn Fn(DVec3) -> Vec3) {
        if !self.motion || self.target == Target::Fresh || now < self.start {
            return;
        }
        let gone = self.gone(now);
        let r = (self.radius + self.width()) * gone;
        let fade = self.fade(now) * (1.0 - smooth(gone) as f32 * 0.6);
        if r <= 0.0 || fade <= 0.0 {
            return;
        }
        let c = self.glow;
        let core = [c[0], c[1], c[2], (fade * 190.0) as u8];
        let wide = [c[0], c[1], c[2], (fade * 60.0) as u8];
        const SIDES: usize = 72;
        let at = |k: usize| {
            let a = k as f64 / SIDES as f64 * std::f64::consts::TAU;
            local(self.middle + DVec3::new(a.cos() * r, a.sin() * r, 0.0))
        };
        for k in 0..SIDES {
            let (a, b) = (at(k), at(k + 1));
            pen.segment_px(a, b, wide, 4.0);
            pen.segment_px(a, b, core, 1.2);
        }
    }
}

/// Points just painted, by their place in their scan, in order.
#[derive(Clone, Debug)]
pub(crate) struct Fresh {
    pub scene: u32,
    indices: Vec<u32>,
}

impl Fresh {
    /// `indices` sorted; `None` when there are none, too many, or not all of them.
    pub fn new(scene: u32, indices: Vec<u32>, count: usize) -> Option<Fresh> {
        (!indices.is_empty() && indices.len() >= count.min(MOST_FRESH) && count <= MOST_FRESH).then_some(Fresh { scene, indices })
    }

    pub fn holds(&self, index: u32) -> bool {
        self.indices.binary_search(&index).is_ok()
    }

    pub fn len(&self) -> usize {
        self.indices.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(p: DVec3) -> Vec3 {
        p.as_vec3()
    }

    #[test]
    fn masks_hold_their_classes() {
        let m = mask(&[7, 18, 255]);
        assert_eq!(m[0], (1 << 7) | (1 << 18));
        assert_eq!(m[7], 1 << 31);
    }

    #[test]
    fn a_wave_runs_out_from_the_middle_then_lets_go() {
        let mut run = PointRun::sweep(DVec3::ZERO, DVec3::new(20.0, 10.0, 4.0), 0.0, Target::All, [255, 255, 255], 0.5, false, true);
        run.start = 1000.0;
        let before = run.frame(500.0, &local, [0.0; 3]);
        assert!(before.on && before.front == 0.0 && before.fade == 1.0, "waiting: the front is at the middle");
        assert_eq!(before.center, [10.0, 5.0, 0.0], "from the middle of the floor");
        let half = run.frame(1000.0 + 650.0, &local, [0.0; 3]);
        let reach = (10.0f32 * 10.0 + 5.0 * 5.0 + 4.0 * 4.0).sqrt();
        assert!(half.front > reach * 0.4 && half.front < reach * 0.7, "{}", half.front);
        let done = run.frame(1000.0 + 1300.0, &local, [0.0; 3]);
        assert!(done.front >= reach, "it passes the farthest point");
        let fading = run.frame(1000.0 + 1300.0 + 225.0, &local, [0.0; 3]);
        assert!((fading.fade - 0.5).abs() < 0.01);
        assert_eq!(run.end(), 1000.0 + 1300.0 + 450.0);
    }

    #[test]
    fn an_appearing_cloud_fades_in_from_the_background() {
        let run = PointRun::sweep(DVec3::ZERO, DVec3::ONE, 0.0, Target::All, [255, 0, 0], 1.0, true, true);
        let fx = run.frame(10.0, &local, [0.1, 0.2, 0.3]);
        assert_eq!((fx.ahead, fx.ahead_rgb), (1.0, [0.1, 0.2, 0.3]));
    }

    #[test]
    fn painted_points_are_held_by_their_place() {
        let fresh = Fresh::new(2, vec![3, 9, 40], 3).unwrap();
        assert!(fresh.holds(9) && !fresh.holds(10));
        assert!(Fresh::new(2, vec![], 0).is_none());
        assert!(Fresh::new(2, vec![1, 2], 5).is_none(), "the journal cut the list short");
        let run = PointRun::paint(DVec3::ZERO, DVec3::ONE, DVec3::splat(0.5), [1, 2, 3], true);
        let fx = run.frame(0.0, &local, [0.0; 3]);
        assert_eq!(fx.target, 1);
        assert_eq!(fx.min, [-FAR; 3], "painted points are found by their bit, not a box");
    }

    #[test]
    fn without_motion_every_point_glows_at_once() {
        let run = PointRun::sweep(DVec3::ZERO, DVec3::splat(10.0), 0.0, Target::All, [255, 255, 255], 0.5, false, false);
        let fx = run.frame(0.0, &local, [0.0; 3]);
        assert_eq!(fx.ahead, 0.0, "nothing is dimmed");
        assert!(fx.width > fx.front * 2.0, "the band covers everything");
        assert_eq!(fx.grow_px, 0.0);
        let later = run.frame(875.0, &local, [0.0; 3]);
        assert!((later.fade - 0.5).abs() < 0.01);
    }
}
