//! What the user has set and wants kept between visits.

use crate::keymap::Keymap;
use crate::session::DEFAULT_BUDGET;
use serde::{Deserialize, Serialize};

pub const POINT_PX_RANGE: (f32, f32) = (1.0, 64.0);
pub const BUDGET_RANGE: (u64, u64) = (10_000, 50_000_000);
pub const MIN_PX_RANGE: (f32, f32) = (0.0, 2000.0);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Point size in device pixels.
    pub point_px: f32,
    pub round_points: bool,
    /// Points drawn per frame at most.
    pub budget: u64,
    /// Parts of the cloud smaller than this on screen are left out.
    pub min_px: f32,
    pub keymap: Keymap,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { point_px: 2.0, round_points: true, budget: DEFAULT_BUDGET, min_px: 40.0, keymap: Keymap::default() }
    }
}

fn clamp_or(value: f32, range: (f32, f32), fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(range.0, range.1)
    } else {
        fallback
    }
}

impl Settings {
    /// Settings read back from storage. Text that is not valid settings gives
    /// the defaults; values out of range are pulled back into range.
    pub fn from_json(text: &str) -> Settings {
        serde_json::from_str::<Settings>(text).unwrap_or_default().sanitized()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string())
    }

    pub fn sanitized(self) -> Settings {
        let defaults = Settings::default();
        Settings {
            point_px: clamp_or(self.point_px, POINT_PX_RANGE, defaults.point_px),
            round_points: self.round_points,
            budget: self.budget.clamp(BUDGET_RANGE.0, BUDGET_RANGE.1),
            min_px: clamp_or(self.min_px, MIN_PX_RANGE, defaults.min_px),
            keymap: self.keymap.sanitized(),
        }
    }
}
