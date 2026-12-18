//! Validation: what in the labels breaks the label list's rules or looks
//! wrong in its shape. Each finding names its object, and its frame when it
//! has one, so the panel can take the user there.

use super::{AttrKind, Taxonomy};
use crate::draw::{geom, Object, Objects, Shape};
use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    MissingAttribute,
    LinkCount,
    LinkTarget,
    ZSpike,
    SelfCrossing,
    DuplicateVertex,
    BoxSize,
    TrackGap,
}

impl Rule {
    pub const ALL: [Rule; 8] = [Rule::MissingAttribute, Rule::LinkCount, Rule::LinkTarget, Rule::ZSpike, Rule::SelfCrossing, Rule::DuplicateVertex, Rule::BoxSize, Rule::TrackGap];

    pub fn title(self) -> &'static str {
        match self {
            Rule::MissingAttribute => "Missing fields",
            Rule::LinkCount => "Link counts",
            Rule::LinkTarget => "Link targets",
            Rule::ZSpike => "Height spikes",
            Rule::SelfCrossing => "Crossing outlines",
            Rule::DuplicateVertex => "Repeated corners",
            Rule::BoxSize => "Box sizes",
            Rule::TrackGap => "Track gaps",
        }
    }
}

/// Which rules are on, and their thresholds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleSettings {
    pub off: Vec<Rule>,
    /// A corner this far off the line of its neighbours is a spike, in metres.
    pub z_spike_m: f64,
    /// Corners nearer than this are repeated, in millimetres.
    pub duplicate_mm: f64,
    /// Key frames further apart than this leave a gap, in frames.
    pub track_gap_frames: usize,
}

impl Default for RuleSettings {
    fn default() -> RuleSettings {
        RuleSettings { off: Vec::new(), z_spike_m: 1.0, duplicate_mm: 5.0, track_gap_frames: 10 }
    }
}

impl RuleSettings {
    pub fn is_on(&self, rule: Rule) -> bool {
        !self.off.contains(&rule)
    }

    pub fn sanitized(mut self) -> RuleSettings {
        let d = RuleSettings::default();
        self.z_spike_m = if self.z_spike_m.is_finite() { self.z_spike_m.clamp(0.01, 100.0) } else { d.z_spike_m };
        self.duplicate_mm = if self.duplicate_mm.is_finite() { self.duplicate_mm.clamp(0.1, 1000.0) } else { d.duplicate_mm };
        self.track_gap_frames = self.track_gap_frames.clamp(1, 10_000);
        self.off.sort();
        self.off.dedup();
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub rule: Rule,
    pub object: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<usize>,
    pub message: String,
}

fn corners(o: &Object) -> Vec<DVec3> {
    o.shape.points().iter().map(|p| DVec3::from(*p)).collect()
}

/// Every finding of the rules that are on.
pub fn validate(objects: &Objects, taxonomy: &Taxonomy, settings: &RuleSettings) -> Vec<Finding> {
    let mut out = Vec::new();
    let names: BTreeMap<&str, &Object> = objects.iter().map(|o| (o.id.0.as_str(), o)).collect();
    for o in objects.iter() {
        let mut find = |rule: Rule, frame: Option<usize>, message: String| {
            if settings.is_on(rule) {
                out.push(Finding { rule, object: o.id.0.clone(), frame, message: format!("{}: {message}", o.name) });
            }
        };
        let class = o.label.as_deref().and_then(|id| taxonomy.find(id));
        if let Some(c) = class {
            for spec in c.attrs.iter().filter(|a| a.required) {
                let given = o.attrs.get(&spec.key).is_some_and(|v| !v.is_null()) || o.frame_attrs.values().any(|m| m.get(&spec.key).is_some_and(|v| !v.is_null()));
                if !given {
                    find(Rule::MissingAttribute, None, format!("{} is required.", spec.name));
                }
                // A choice whose list no longer holds the value given.
                if let (AttrKind::Choice { options }, Some(v)) = (&spec.kind, o.attrs.get(&spec.key).and_then(|v| v.as_str())) {
                    if !options.iter().any(|x| x == v) {
                        find(Rule::MissingAttribute, None, format!("{} is \u{201c}{v}\u{201d}, which its form no longer offers.", spec.name));
                    }
                }
            }
            for rule in &c.links {
                let count = o.links.iter().filter(|l| l.kind == rule.kind).count();
                if count < rule.min {
                    find(Rule::LinkCount, None, format!("needs at least {} {} links; it has {count}.", rule.min, rule.kind));
                }
                if let Some(max) = rule.max.filter(|m| count > *m) {
                    find(Rule::LinkCount, None, format!("has {count} {} links, at most {max} allowed.", rule.kind));
                }
            }
            if let (Shape::Cuboid { size, .. }, Some(range)) = (&o.shape, c.size) {
                for (k, axis) in ["long", "wide", "high"].iter().enumerate() {
                    let [lo, hi] = range[k];
                    if size[k] < lo - 1e-6 || size[k] > hi + 1e-6 {
                        find(Rule::BoxSize, None, format!("{:.2} m {axis}, outside {}'s {lo:.2} to {hi:.2} m.", size[k], c.name));
                    }
                }
            }
        }
        for l in &o.links {
            match names.get(l.to.0.as_str()) {
                None => find(Rule::LinkTarget, None, format!("its {} link points to an object that is gone ({}).", l.kind, l.to.0)),
                Some(t) => {
                    let allowed = class.and_then(|c| c.links.iter().find(|r| r.kind == l.kind)).map(|r| &r.to);
                    if let Some(allowed) = allowed {
                        if !t.label.as_ref().is_some_and(|tl| allowed.contains(tl)) {
                            let wanted: Vec<&str> = allowed.iter().filter_map(|id| taxonomy.find(id)).map(|c| c.name.as_str()).collect();
                            find(Rule::LinkTarget, None, format!("its {} link goes to {}, which is not a {}.", l.kind, t.name, wanted.join(" or ")));
                        }
                    } else if class.is_some() {
                        find(Rule::LinkTarget, None, format!("its label has no {} links, yet it has one to {}.", l.kind, t.name));
                    }
                }
            }
        }
        let pts = corners(o);
        let closed = matches!(o.shape, Shape::Polygon { .. });
        if pts.len() >= 3 {
            let n = pts.len();
            let inner: Vec<usize> = if closed { (0..n).collect() } else { (1..n - 1).collect() };
            for i in inner {
                let (a, p, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
                let (da, db) = ((p - a).truncate().length(), (b - p).truncate().length());
                let share = if da + db > 0.0 { da / (da + db) } else { 0.5 };
                let level = a.z + (b.z - a.z) * share;
                let off = p.z - level;
                // Above (or below) both neighbours by more than the threshold:
                // a slope is not a spike, nor are a spike's neighbours.
                let (up, down) = (p.z - a.z, p.z - b.z);
                if up.signum() == down.signum() && up.abs().min(down.abs()) > settings.z_spike_m {
                    find(Rule::ZSpike, None, format!("corner {} stands {:.2} m off the line of its neighbours.", i + 1, off.abs()));
                }
            }
        }
        if closed && pts.len() >= 4 && geom::self_crossing(&pts, true) {
            find(Rule::SelfCrossing, None, "its outline crosses itself.".into());
        }
        let pairs = if closed { pts.len() } else { pts.len().saturating_sub(1) };
        for i in 0..pairs {
            let j = (i + 1) % pts.len();
            let gap = (pts[j] - pts[i]).length() * 1000.0;
            if gap < settings.duplicate_mm {
                find(Rule::DuplicateVertex, None, format!("corners {} and {} are {gap:.0} mm apart.", i + 1, j + 1));
            }
        }
        if let Some(track) = &o.track {
            let keys: Vec<usize> = track.keys.keys().copied().collect();
            for w in keys.windows(2) {
                if w[1] - w[0] > settings.track_gap_frames {
                    find(Rule::TrackGap, Some(w[0]), format!("no key frame from frame {} to frame {}; the box between is guessed.", w[0], w[1]));
                }
            }
        }
    }
    out
}

/// The middle of an object, for framing the view on it.
pub fn middle(o: &Object) -> DVec3 {
    match &o.shape {
        Shape::Cuboid { center, .. } => DVec3::from(*center),
        _ => {
            let pts = corners(o);
            pts.iter().fold(DVec3::ZERO, |a, p| a + *p) / pts.len().max(1) as f64
        }
    }
}

/// How big an object is in plan, for framing the view on it.
pub fn reach(o: &Object) -> f64 {
    match &o.shape {
        Shape::Cuboid { size, .. } => DVec2::new(size[0], size[1]).length(),
        _ => {
            let pts = corners(o);
            let (lo, hi) = pts.iter().fold((DVec2::splat(f64::MAX), DVec2::splat(f64::MIN)), |(lo, hi), p| (lo.min(p.truncate()), hi.max(p.truncate())));
            (hi - lo).length()
        }
    }
}
