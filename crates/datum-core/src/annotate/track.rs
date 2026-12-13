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
