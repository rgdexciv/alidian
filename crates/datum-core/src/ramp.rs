//! Colour ramps: a run of colours a value from 0 to 1 is looked up in.

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

/// The ramp used until the user picks another.
pub const DEFAULT: &str = "Spectrum";
/// Stops a ramp may have at most.
pub const MAX_STOPS: usize = 32;

/// A position from 0 to 1 and the colour there.
pub type Stop = (f32, [u8; 3]);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ramp {
    name: String,
    stops: Vec<Stop>,
}

impl Ramp {
    /// A ramp from stops in any order. Positions are pulled into 0 to 1,
    /// stops that are not numbers are dropped, and the rest are sorted.
    pub fn new(name: &str, stops: Vec<Stop>) -> Ramp {
        Ramp { name: name.trim().to_string(), stops }.sanitized()
    }

    pub fn sanitized(mut self) -> Ramp {
        self.name = self.name.trim().to_string();
        self.stops.retain(|s| !s.0.is_nan());
        for stop in &mut self.stops {
            stop.0 = stop.0.clamp(0.0, 1.0);
        }
        self.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.stops.truncate(MAX_STOPS);
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }

    /// The colour at `t`. Values outside 0 to 1 take the nearest end.
    pub fn sample(&self, t: f32) -> [u8; 3] {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        let Some(first) = self.stops.first() else {
            return [128; 3];
        };
        if t <= first.0 {
            return first.1;
        }
        for pair in self.stops.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if t <= b.0 {
                let width = b.0 - a.0;
                let k = if width > 0.0 { (t - a.0) / width } else { 1.0 };
                return [0, 1, 2].map(|c| (f32::from(a.1[c]) + (f32::from(b.1[c]) - f32::from(a.1[c])) * k).round() as u8);
            }
        }
        self.stops[self.stops.len() - 1].1
    }

    /// The ramp as 256 colours, for the renderer.
    pub fn lut(&self) -> [[u8; 4]; 256] {
        let mut out = [[0, 0, 0, 255]; 256];
        for (i, cell) in out.iter_mut().enumerate() {
            let c = self.sample(i as f32 / 255.0);
            *cell = [c[0], c[1], c[2], 255];
        }
        out
    }
}

/// The ramps that are always there. Their names cannot be reused.
pub fn builtin() -> &'static [Ramp] {
    static RAMPS: OnceLock<Vec<Ramp>> = OnceLock::new();
    RAMPS.get_or_init(|| {
        vec![
            Ramp::new("Spectrum", vec![(0.0, [38, 18, 96]), (0.25, [30, 92, 150]), (0.5, [28, 150, 128]), (0.75, [140, 196, 70]), (1.0, [248, 228, 60])]),
            Ramp::new("Terrain", vec![(0.0, [24, 74, 62]), (0.3, [92, 138, 72]), (0.55, [186, 172, 104]), (0.8, [148, 108, 84]), (1.0, [244, 244, 240])]),
            Ramp::new("Heat", vec![(0.0, [12, 6, 20]), (0.35, [150, 24, 36]), (0.65, [236, 112, 24]), (0.88, [250, 214, 80]), (1.0, [255, 250, 230])]),
            Ramp::new("Diverging", vec![(0.0, [44, 92, 190]), (0.5, [232, 232, 232]), (1.0, [196, 60, 52])]),
            Ramp::new("Grey", vec![(0.0, [24, 24, 24]), (1.0, [240, 240, 240])]),
        ]
    })
}

pub fn is_builtin(name: &str) -> bool {
    builtin().iter().any(|r| r.name == name)
}

/// A ramp by name, among the built-in ones and the user's.
pub fn find<'a>(name: &str, user: &'a [Ramp]) -> Option<&'a Ramp> {
    builtin().iter().chain(user).find(|r| r.name == name)
}
