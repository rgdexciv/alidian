//! What the user has set and wants kept between visits.

use crate::keymap::Keymap;
use crate::layout::Dock;
use crate::measure::Units;
use crate::ramp::{self, Ramp};
use crate::session::DEFAULT_BUDGET;
use serde::{Deserialize, Serialize};

pub const POINT_PX_RANGE: (f32, f32) = (1.0, 64.0);
pub const BUDGET_RANGE: (u64, u64) = (10_000, 50_000_000);
/// Files with more points than this are indexed in parts, out of memory.
pub const LARGE_RANGE: (u64, u64) = (10_000, 100_000_000);
pub const MIN_PX_RANGE: (f32, f32) = (0.0, 2000.0);
pub const EDL_RANGE: (f32, f32) = (0.0, 3.0);
/// Ramps a user may keep.
pub const MAX_RAMPS: usize = 64;
pub const THEMES: [&str; 2] = ["dark", "light"];
/// The version settings are written as. Older and newer ones are read as
/// far as their fields go.
pub const SETTINGS_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Point size in device pixels.
    pub point_px: f32,
    pub round_points: bool,
    /// Grow the coarsest points on screen so they close the gaps between them.
    pub adaptive: bool,
    /// Points drawn per frame at most.
    pub budget: u64,
    /// Files with more points than this are indexed in parts.
    pub large_above: u64,
    /// Parts of the cloud smaller than this on screen are left out.
    pub min_px: f32,
    /// Strength of the depth shading; 0 is off.
    pub edl: f32,
    /// "dark" or "light".
    pub theme: String,
    /// The colour ramp in use, by name.
    pub ramp: String,
    /// Ramps the user made.
    pub ramps: Vec<Ramp>,
    /// The colour of the one-colour mode.
    pub single: [u8; 3],
    /// How lengths are written.
    pub units: Units,
    /// Where the panels sit, and layouts saved by name.
    pub dock: Dock,
    pub docks: std::collections::BTreeMap<String, Dock>,
    pub keymap: Keymap,
    /// Snapping and how finely curves are drawn.
    pub draw: crate::draw::DrawSettings,
    /// Who works here: the hat and the typed name.
    pub person: crate::workflow::Person,
    /// Whether agents may drive this tab, how much, and the port they come in on.
    pub agents: crate::agent::AgentSettings,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            point_px: 2.0,
            round_points: true,
            adaptive: true,
            budget: DEFAULT_BUDGET,
            large_above: crate::octree::OUT_OF_CORE_ABOVE,
            min_px: 40.0,
            edl: 1.0,
            theme: THEMES[0].to_string(),
            ramp: ramp::DEFAULT.to_string(),
            ramps: Vec::new(),
            single: [222, 226, 232],
            units: Units::default(),
            dock: Dock::default(),
            docks: std::collections::BTreeMap::new(),
            keymap: Keymap::default(),
            draw: crate::draw::DrawSettings::default(),
            person: crate::workflow::Person::default(),
            agents: crate::agent::AgentSettings::default(),
        }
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
    /// Settings read back from storage; values out of range are pulled back
    /// into range. See `from_json_checked`.
    pub fn from_json(text: &str) -> Settings {
        Self::from_json_checked(text).0
    }

    /// Settings read back from storage field by field: a field that cannot
    /// be read is set back to its default on its own, and named in the list
    /// returned, so one bad field never costs the rest. Fields this version
    /// does not know are left out.
    pub fn from_json_checked(text: &str) -> (Settings, Vec<String>) {
        if text.trim().is_empty() {
            return (Settings::default(), Vec::new());
        }
        let Ok(serde_json::Value::Object(saved)) = serde_json::from_str::<serde_json::Value>(text) else {
            return (Settings::default(), vec!["everything".into()]);
        };
        let Ok(serde_json::Value::Object(mut merged)) = serde_json::to_value(Settings::default()) else {
            return (Settings::default(), vec!["everything".into()]);
        };
        let mut reset = Vec::new();
        for (key, value) in saved {
            if !merged.contains_key(&key) {
                continue;
            }
            let mut trial = merged.clone();
            trial.insert(key.clone(), value.clone());
            if serde_json::from_value::<Settings>(serde_json::Value::Object(trial)).is_ok() {
                merged.insert(key, value);
            } else {
                reset.push(key);
            }
        }
        (serde_json::from_value::<Settings>(serde_json::Value::Object(merged)).unwrap_or_default().sanitized(), reset)
    }

    pub fn to_json(&self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::Object(mut fields)) => {
                fields.insert("version".into(), SETTINGS_VERSION.into());
                serde_json::Value::Object(fields).to_string()
            }
            _ => "{}".to_string(),
        }
    }

    pub fn sanitized(self) -> Settings {
        let defaults = Settings::default();
        // A saved ramp must have a name of its own and at least one colour.
        let mut ramps: Vec<Ramp> = Vec::new();
        for candidate in self.ramps.into_iter().map(Ramp::sanitized) {
            let taken = ramp::is_builtin(candidate.name()) || ramps.iter().any(|r| r.name() == candidate.name());
            if !candidate.name().is_empty() && !candidate.stops().is_empty() && !taken && ramps.len() < MAX_RAMPS {
                ramps.push(candidate);
            }
        }
        let ramp = if ramp::find(&self.ramp, &ramps).is_some() { self.ramp } else { defaults.ramp };
        Settings {
            point_px: clamp_or(self.point_px, POINT_PX_RANGE, defaults.point_px),
            round_points: self.round_points,
            adaptive: self.adaptive,
            budget: self.budget.clamp(BUDGET_RANGE.0, BUDGET_RANGE.1),
            large_above: self.large_above.clamp(LARGE_RANGE.0, LARGE_RANGE.1),
            min_px: clamp_or(self.min_px, MIN_PX_RANGE, defaults.min_px),
            edl: clamp_or(self.edl, EDL_RANGE, defaults.edl),
            theme: if THEMES.contains(&self.theme.as_str()) { self.theme } else { defaults.theme },
            ramp,
            ramps,
            single: self.single,
            units: self.units.sanitized(),
            dock: self.dock.sanitized(),
            docks: self.docks.into_iter().filter(|(name, _)| !name.trim().is_empty()).take(32).map(|(name, dock)| (name.trim().to_string(), dock.sanitized())).collect(),
            keymap: self.keymap.sanitized(),
            draw: self.draw.sanitized(),
            person: crate::workflow::Person { name: crate::workflow::Person::clean_name(&self.person.name).unwrap_or_default(), role: self.person.role },
            agents: self.agents.sanitized(),
        }
    }
}
