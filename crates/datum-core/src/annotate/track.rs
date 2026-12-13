//! A box followed through the frames of a recording: key frames where the
//! box was placed, and the frames between them filled in.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

/// Where a box is on one frame, in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxPose {
    pub center: [f64; 3],
    pub size: [f64; 3],
    /// Heading in radians from the x axis.
    pub yaw: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// The frames the box was placed on, by frame number.
    pub keys: BTreeMap<usize, BoxPose>,
}

/// The turn from `a` to `b` the shorter way round, in radians (-π..π].
pub fn turn(a: f64, b: f64) -> f64 {
    let d = (b - a).rem_euclid(TAU);
    if d > PI {
        d - TAU
    } else {
        d
    }
}

fn mix(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

impl Track {
    /// The box on a frame: a key as it was placed; between keys, its middle
    /// and size in a straight line and its heading the shorter way round;
    /// before the first key and after the last, nothing.
    pub fn at(&self, frame: usize) -> Option<BoxPose> {
        if let Some(key) = self.keys.get(&frame) {
            return Some(*key);
        }
        let (&f0, a) = self.keys.range(..frame).next_back()?;
        let (&f1, b) = self.keys.range(frame..).next()?;
        let t = (frame - f0) as f64 / (f1 - f0) as f64;
        Some(BoxPose { center: mix(a.center, b.center, t), size: mix(a.size, b.size, t), yaw: a.yaw + turn(a.yaw, b.yaw) * t })
    }

    /// The first and last key frames.
    pub fn span(&self) -> Option<(usize, usize)> {
        Some((*self.keys.keys().next()?, *self.keys.keys().next_back()?))
    }
}

/// Points this far beyond a predicted box are still looked at, in metres.
pub const SEARCH_MARGIN: f64 = 0.5;
/// Fewer points than this and the object is taken as gone.
pub const LEAST_POINTS: usize = 10;
/// Points this close to the ground are ground, in metres.
const ABOVE_GROUND: f64 = 0.2;
/// A box that moved less than this keeps its heading, in metres.
const TURN_AFTER: f64 = 0.3;

/// The next frame's box for an object moving at `velocity` (per frame):
/// predicted ahead, then centred on the points above the ground inside the
/// prediction grown by `SEARCH_MARGIN`; its size kept, its heading taken
/// from the way it moved (the end nearer its old heading). `None` when
/// fewer than `LEAST_POINTS` are there. Returns the box and its new velocity.
/// Where Follow can find a box in the next frame: the middle of its reach
/// in plan, how far round that it may look, and the heights it looks between.
/// The window starts at the predicted place and moves at most five times
/// by less than its own size.
pub fn follow_reach(prev: &BoxPose, velocity: glam::DVec3) -> (glam::DVec2, f64, [f64; 2]) {
    let half = [prev.size[0] / 2.0 + SEARCH_MARGIN, prev.size[1] / 2.0 + SEARCH_MARGIN, prev.size[2] / 2.0 + SEARCH_MARGIN];
    let at = glam::DVec3::from(prev.center) + velocity;
    (at.truncate(), half[0].hypot(half[1]) * 6.0, [at.z - half[2], at.z + half[2]])
}

pub fn follow(prev: BoxPose, velocity: glam::DVec3, points: &[glam::DVec3], ground: &dyn Fn(glam::DVec2) -> Option<f64>) -> Option<(BoxPose, glam::DVec3)> {
    use glam::{DVec2, DVec3};
    let start = DVec3::from(prev.center);
    let (s, c) = prev.yaw.sin_cos();
    let half = [prev.size[0] / 2.0 + SEARCH_MARGIN, prev.size[1] / 2.0 + SEARCH_MARGIN, prev.size[2] / 2.0 + SEARCH_MARGIN];
    // Only points the window can reach are looked at, and only they are asked for their ground.
    let (mid, reach, heights) = follow_reach(&prev, velocity);
    let standing: Vec<DVec3> = points
        .iter()
        .copied()
        .filter(|p| p.is_finite() && (p.truncate() - mid).length() <= reach && (heights[0]..=heights[1]).contains(&p.z))
        .filter(|p| ground(p.truncate()).is_none_or(|g| p.z - g > ABOVE_GROUND))
        .collect();
    let around = |at: DVec3| -> Option<DVec3> {
        let inside: Vec<&DVec3> = standing
            .iter()
            .filter(|p| {
                let d = **p - at;
                let (u, v) = (d.x * c + d.y * s, -d.x * s + d.y * c);
                u.abs() <= half[0] && v.abs() <= half[1] && d.z.abs() <= half[2]
            })
            .collect();
        (inside.len() >= LEAST_POINTS).then(|| inside.iter().fold(DVec3::ZERO, |a, p| a + **p) / inside.len() as f64)
    };
    // Predicted ahead, then the window moved onto the points it finds until
    // it settles: a prediction that falls short still ends on the object.
    let mut at = start + velocity;
    let mut mean = around(at)?;
    for _ in 0..4 {
        let step = DVec3::new(mean.x - at.x, mean.y - at.y, 0.0);
        if step.length() < 0.01 {
            break;
        }
        at += step;
        mean = around(at)?;
    }
    let plan = DVec2::new(mean.x, mean.y);
    let guess = at;
    let z = ground(plan).map_or(guess.z, |g| g + prev.size[2] / 2.0);
    let center = DVec3::new(plan.x, plan.y, z);
    let moved = center - start;
    let yaw = if moved.truncate().length() > TURN_AFTER {
        let way = moved.y.atan2(moved.x);
        // A box looks the same from either end: keep the end nearer its old heading.
        if turn(prev.yaw, way).abs() <= std::f64::consts::FRAC_PI_2 {
            way
        } else {
            way + std::f64::consts::PI
        }
    } else {
        prev.yaw
    };
    Some((BoxPose { center: center.to_array(), size: prev.size, yaw: prev.yaw + turn(prev.yaw, yaw) }, moved))
}
