//! What decides a point's colour.

use crate::cloud::Attrs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The colour stored with each point.
    Rgb,
    Intensity,
    Height,
    Class,
    Return,
    /// Distance from the eye.
    Distance,
    /// One colour for every point.
    Single,
    /// The labels painted on points; the rest in their own colour.
    Label,
    /// How far each point stands from the reference of a deviation measured.
    Deviation,
    /// What changed between two scans: added, removed, unchanged, not covered.
    Change,
}

impl Mode {
    pub const ALL: [Mode; 10] = [Mode::Rgb, Mode::Intensity, Mode::Height, Mode::Class, Mode::Return, Mode::Distance, Mode::Single, Mode::Label, Mode::Deviation, Mode::Change];

    pub fn id(self) -> &'static str {
        match self {
            Mode::Rgb => "rgb",
            Mode::Intensity => "intensity",
            Mode::Height => "height",
            Mode::Class => "class",
            Mode::Return => "return",
            Mode::Distance => "distance",
            Mode::Single => "single",
            Mode::Label => "label",
            Mode::Deviation => "deviation",
            Mode::Change => "change",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Mode::Rgb => "True colour",
            Mode::Intensity => "Intensity",
            Mode::Height => "Height",
            Mode::Class => "Class",
            Mode::Return => "Return number",
            Mode::Distance => "Distance",
            Mode::Single => "One colour",
            Mode::Label => "Painted labels",
            Mode::Deviation => "Deviation",
            Mode::Change => "Change",
        }
    }

    pub fn parse(id: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The attribute a cloud must carry for this mode to show anything.
    pub fn needs(self) -> Option<Attrs> {
        match self {
            Mode::Rgb => Some(Attrs::RGB),
            Mode::Intensity => Some(Attrs::INTENSITY),
            Mode::Class => Some(Attrs::CLASS),
            Mode::Return => Some(Attrs::RETURNS),
            Mode::Height | Mode::Distance | Mode::Single | Mode::Label | Mode::Deviation | Mode::Change => None,
        }
    }

    /// Why a cloud without the needed attribute cannot be shown this way.
    pub fn missing(self) -> &'static str {
        match self {
            Mode::Rgb => "This cloud has no colour of its own.",
            Mode::Intensity => "This cloud has no intensity.",
            Mode::Class => "This cloud has no classes.",
            Mode::Return => "This cloud has no return numbers.",
            Mode::Deviation => "Measure a deviation first: Survey, Inspection.",
            Mode::Change => "Detect change between two scans first: Survey, Tracking.",
            _ => "",
        }
    }

    /// The value is looked up in the colour ramp.
    pub fn uses_ramp(self) -> bool {
        matches!(self, Mode::Intensity | Mode::Height | Mode::Return | Mode::Distance)
    }

    /// The unit of the mode's range, for labels.
    pub fn unit(self) -> &'static str {
        match self {
            Mode::Height | Mode::Distance => "m",
            _ => "",
        }
    }

    /// The number the point shader knows this mode by.
    pub fn shader_id(self) -> i32 {
        // Painted labels and deviations are drawn as true colour, from colours worked out per point.
        let shown = if matches!(self, Mode::Label | Mode::Deviation | Mode::Change) { Mode::Rgb } else { self };
        Mode::ALL.iter().position(|m| *m == shown).unwrap_or(0) as i32
    }
}

/// What the renderer needs to colour points this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub mode: Mode,
    /// The values mapped to the two ends of the ramp.
    pub range: [f32; 2],
    pub ramp: [[u8; 4]; 256],
    pub classes: [[u8; 4]; 256],
    pub single: [u8; 3],
    /// Strength of the depth shading; 0 turns it off.
    pub edl: f32,
    pub background: [f32; 3],
}

/// The range that holds the middle 96% of the values, so a few stray values
/// do not wash the colours out. Sorts `values`. Never returns an empty range.
pub fn percentile_range(values: &mut Vec<f32>) -> (f32, f32) {
    values.retain(|v| v.is_finite());
    if values.is_empty() {
        return (0.0, 1.0);
    }
    values.sort_by(f32::total_cmp);
    let n = values.len();
    let (lo, hi) = (values[n * 2 / 100], values[(n * 98 / 100).min(n - 1)]);
    if hi > lo {
        (lo, hi)
    } else {
        (lo - 0.5, lo + 0.5)
    }
}

fn hue(degrees: f32) -> [u8; 4] {
    // A fairly bright, not too loud colour at a hue.
    let (s, v) = (0.55_f32, 0.86_f32);
    let h = degrees.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8, 255]
}

/// A colour for each of the 256 classes a point can have. The first
/// nineteen follow the usual meanings of LAS classes; the rest are spread
/// around the colour wheel so each is visible.
pub fn class_colours() -> [[u8; 4]; 256] {
    let mut table = [[0, 0, 0, 255]; 256];
    for (class, cell) in table.iter_mut().enumerate() {
        *cell = hue(class as f32 * 47.0);
    }
    let standard: [[u8; 3]; 19] = [
        [150, 150, 150], // 0 never classified
        [196, 196, 196], // 1 unassigned
        [150, 110, 70],  // 2 ground
        [150, 200, 110], // 3 low vegetation
        [90, 170, 80],   // 4 medium vegetation
        [40, 120, 50],   // 5 high vegetation
        [220, 120, 70],  // 6 building
        [230, 60, 160],  // 7 low noise
        [240, 220, 90],  // 8 model key point
        [60, 130, 220],  // 9 water
        [120, 120, 140], // 10 rail
        [90, 90, 100],   // 11 road surface
        [200, 160, 220], // 12 overlap
        [250, 240, 120], // 13 wire guard
        [250, 200, 60],  // 14 wire conductor
        [190, 90, 200],  // 15 transmission tower
        [255, 170, 90],  // 16 wire connector
        [120, 170, 200], // 17 bridge deck
        [250, 40, 90],   // 18 high noise
    ];
    for (class, c) in standard.iter().enumerate() {
        table[class] = [c[0], c[1], c[2], 255];
    }
    table
}
