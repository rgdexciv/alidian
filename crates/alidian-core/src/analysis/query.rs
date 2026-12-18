//! Queries: questions an agent asks of the cloud itself, every point of it,
//! answered with numbers. They run in the cloud's worker like an analysis,
//! change nothing, add no result, and keep their answers small.

use super::{class_name, Chunk, Cloud};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Rows a section has at most; a finer step is widened to keep to it.
pub const MOST_ROWS: usize = 2_000;
/// Points a sample gives at most.
pub const MOST_SAMPLE: usize = 1_000;
/// Corners an outline may have.
pub const MOST_CORNERS: usize = 2_000;
/// Points a section's line may have.
pub const MOST_LINE: usize = 1_000;
/// Answers kept for agents to collect.
pub const KEPT_ANSWERS: usize = 32;
/// Points painted by one command at most.
pub const MOST_PAINTED: usize = 5_000_000;

/// The places in their source (file order) of every point inside a region
/// question's place, of the classes given when any, sorted; refused when more
/// than `most` are inside.
pub fn inside(ask: &Ask, classes: Option<&[u8]>, most: usize, cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Result<Vec<u32>, String> {
    let Ask::Region { min, max, polygon, z } = ask else {
        return Err("Painting takes a place: a box or an outline.".into());
    };
    let area = Area::of(min, max, polygon, z)?;
    let (lo, hi) = area.reach();
    let (mut found, mut count) = (Vec::new(), 0usize);
    each_point(cloud, lo, hi, progress, |c, i| {
        let (Some(p), Some(at)) = (c.world.get(i), c.index.get(i)) else { return };
        if area.has(*p) && classes.is_none_or(|list| list.contains(&class_of(c, i))) {
            count += 1;
            if count <= most {
                found.push(*at);
            }
        }
    });
    if count > most {
        return Err(format!("{count} points are inside; at most {most} are painted at a time: paint a smaller place."));
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// Sorted places as runs of [first, how many].
pub fn runs(sorted: &[u32]) -> Vec<[u32; 2]> {
    let mut out: Vec<[u32; 2]> = Vec::new();
    for &i in sorted {
        match out.last_mut() {
            Some(run) if run[0].checked_add(run[1]) == Some(i) => run[1] += 1,
            _ => out.push([i, 1]),
        }
    }
    out
}

/// Refuse a question that cannot be answered before it goes to the worker.
pub fn check(ask: &Ask) -> Result<(), String> {
    struct Nothing;
    impl Cloud for Nothing {
        fn count(&self) -> u64 {
            0
        }
        fn each(&self, _: &mut dyn FnMut(&Chunk) -> bool) {}
    }
    answer(ask, &Nothing, &mut |_| {}).map(|_| ()).or_else(|why| if why == "The cloud has no points." { Ok(()) } else { Err(why) })
}

fn half() -> f64 {
    0.5
}

fn one() -> f64 {
    1.0
}

fn two_hundred() -> usize {
    200
}

/// A question for the cloud.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "query", rename_all = "lowercase", deny_unknown_fields)]
pub enum Ask {
    /// The heights of the points within `radius` of a place in plan.
    Height {
        at: [f64; 2],
        #[serde(default = "half")]
        radius: f64,
    },
    /// What is inside a box in plan (`min`, `max`) or an outline (`polygon`),
    /// within a height range `z` when given.
    Region {
        #[serde(default)]
        min: Option<[f64; 2]>,
        #[serde(default)]
        max: Option<[f64; 2]>,
        #[serde(default)]
        polygon: Option<Vec<[f64; 2]>>,
        #[serde(default)]
        z: Option<[f64; 2]>,
    },
    /// Heights along a line, a row every `step` metres, from the points within
    /// `width` / 2 of it.
    Section {
        line: Vec<[f64; 2]>,
        #[serde(default = "one")]
        width: f64,
        #[serde(default = "one")]
        step: f64,
    },
    /// The point nearest a place.
    Nearest { to: [f64; 3] },
    /// Points per class in the whole cloud.
    Classes,
    /// Up to `count` points spread evenly through a place, with what they hold.
    Sample {
        #[serde(default)]
        min: Option<[f64; 2]>,
        #[serde(default)]
        max: Option<[f64; 2]>,
        #[serde(default)]
        polygon: Option<Vec<[f64; 2]>>,
        #[serde(default)]
        z: Option<[f64; 2]>,
        #[serde(default = "two_hundred")]
        count: usize,
    },
}

/// A place in plan, with a height range.
struct Area {
    lo: [f64; 2],
    hi: [f64; 2],
    ring: Option<Vec<[f64; 3]>>,
    z: [f64; 2],
    size: f64,
}

fn finite(values: &[f64]) -> bool {
    values.iter().all(|v| v.is_finite())
}

impl Area {
    fn of(min: &Option<[f64; 2]>, max: &Option<[f64; 2]>, polygon: &Option<Vec<[f64; 2]>>, z: &Option<[f64; 2]>) -> Result<Area, String> {
        let z = match z {
            None => [f64::MIN, f64::MAX],
            Some(z) if finite(z) && z[0] <= z[1] => *z,
            Some(_) => return Err("A height range \"z\" is [low, high], low first.".into()),
        };
        match (polygon, min, max) {
            (Some(ring), _, _) => {
                if ring.len() < 3 || ring.len() > MOST_CORNERS || !ring.iter().all(|p| finite(p)) {
                    return Err(format!("An outline is 3 to {MOST_CORNERS} corners, each [x, y]."));
                }
                let n = ring.len();
                let size = (0..n).map(|i| ring[i][0] * ring[(i + 1) % n][1] - ring[(i + 1) % n][0] * ring[i][1]).sum::<f64>().abs() / 2.0;
                if size <= 0.0 {
                    return Err("The outline encloses nothing.".into());
                }
                let lo = [0, 1].map(|k| ring.iter().map(|p| p[k]).fold(f64::MAX, f64::min));
                let hi = [0, 1].map(|k| ring.iter().map(|p| p[k]).fold(f64::MIN, f64::max));
                Ok(Area { lo, hi, ring: Some(ring.iter().map(|p| [p[0], p[1], 0.0]).collect()), z, size })
            }
            (None, Some(lo), Some(hi)) if finite(lo) && finite(hi) && lo[0] < hi[0] && lo[1] < hi[1] => Ok(Area { lo: *lo, hi: *hi, ring: None, z, size: (hi[0] - lo[0]) * (hi[1] - lo[1]) }),
            (None, Some(_), Some(_)) => Err("A box is \"min\" [x, y] and \"max\" [x, y], each of max above min.".into()),
            _ => Err("This needs a place: \"min\" and \"max\" corners [x, y], or a \"polygon\" of corners.".into()),
        }
    }

    fn has(&self, p: [f64; 3]) -> bool {
        p[2] >= self.z[0]
            && p[2] <= self.z[1]
            && p[0] >= self.lo[0]
            && p[0] <= self.hi[0]
            && p[1] >= self.lo[1]
            && p[1] <= self.hi[1]
            && self.ring.as_ref().is_none_or(|ring| super::volume::inside(p[0], p[1], ring))
    }

    fn reach(&self) -> ([f64; 3], [f64; 3]) {
        ([self.lo[0], self.lo[1], self.z[0]], [self.hi[0], self.hi[1], self.z[1]])
    }
}

/// Visit every point of a cloud within a box, telling `progress` how far.
fn each_point(cloud: &dyn Cloud, lo: [f64; 3], hi: [f64; 3], progress: &mut dyn FnMut(f32), mut visit: impl FnMut(&Chunk, usize)) {
    let total = cloud.count().max(1) as f64;
    let mut seen = 0u64;
    cloud.each_in(lo, hi, &mut |c| {
        for i in 0..c.world.len() {
            visit(c, i);
        }
        seen += c.world.len() as u64;
        progress((seen as f64 / total).min(1.0) as f32);
        true
    });
}

fn class_of(c: &Chunk, i: usize) -> u8 {
    c.class.get(i).copied().unwrap_or(0)
}

fn point_json(c: &Chunk, i: usize) -> Value {
    let mut p = Map::new();
    p.insert("place".into(), json!(c.world.get(i)));
    p.insert("class".into(), json!(class_name(class_of(c, i))));
    if let Some(v) = c.intensity.get(i) {
        p.insert("intensity".into(), json!(v));
    }
    if let Some(v) = c.rgb.get(i) {
        p.insert("rgb".into(), json!(v));
    }
    Value::Object(p)
}

/// Lowest, highest and the sum of heights, kept as points come.
#[derive(Default)]
struct Span {
    n: u64,
    lo: f64,
    hi: f64,
    sum: f64,
}

impl Span {
    fn add(&mut self, z: f64) {
        if self.n == 0 {
            (self.lo, self.hi) = (z, z);
        }
        self.n += 1;
        self.lo = self.lo.min(z);
        self.hi = self.hi.max(z);
        self.sum += z;
    }

    fn mean(&self) -> Option<f64> {
        (self.n > 0).then(|| self.sum / self.n as f64)
    }

    fn low(&self) -> Option<f64> {
        (self.n > 0).then_some(self.lo)
    }

    fn high(&self) -> Option<f64> {
        (self.n > 0).then_some(self.hi)
    }
}

/// Answer a question about a cloud.
pub fn answer(ask: &Ask, cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Result<Value, String> {
    match ask {
        Ask::Height { at, radius } => {
            if !(finite(at) && radius.is_finite() && *radius > 0.0 && *radius <= 1000.0) {
                return Err("A height is asked at [x, y], within a radius above 0 and up to 1000 m.".into());
            }
            let (mut all, mut ground) = (Span::default(), Span::default());
            let r2 = radius * radius;
            each_point(cloud, [at[0] - radius, at[1] - radius, f64::MIN], [at[0] + radius, at[1] + radius, f64::MAX], progress, |c, i| {
                let Some(p) = c.world.get(i) else { return };
                if (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) <= r2 {
                    all.add(p[2]);
                    if class_of(c, i) == 2 {
                        ground.add(p[2]);
                    }
                }
            });
            Ok(json!({ "count": all.n, "lowest": all.low(), "highest": all.high(), "mean": all.mean(), "ground": ground.mean() }))
        }
        Ask::Region { min, max, polygon, z } => {
            let area = Area::of(min, max, polygon, z)?;
            let (lo, hi) = area.reach();
            let mut heights = Span::default();
            let mut classes: BTreeMap<u8, u64> = BTreeMap::new();
            let (mut fmin, mut fmax) = ([f64::MAX; 3], [f64::MIN; 3]);
            each_point(cloud, lo, hi, progress, |c, i| {
                let Some(p) = c.world.get(i).copied() else { return };
                if area.has(p) {
                    heights.add(p[2]);
                    *classes.entry(class_of(c, i)).or_default() += 1;
                    for k in 0..3 {
                        fmin[k] = fmin[k].min(p[k]);
                        fmax[k] = fmax[k].max(p[k]);
                    }
                }
            });
            let classes: Map<String, Value> = classes.into_iter().map(|(k, n)| (class_name(k), json!(n))).collect();
            let filled = (heights.n > 0).then(|| json!({ "min": fmin, "max": fmax }));
            Ok(json!({
                "count": heights.n,
                "classes": classes,
                "height": { "low": heights.low(), "high": heights.high(), "mean": heights.mean() },
                "filled": filled,
                "area": area.size,
                "density": heights.n as f64 / area.size,
            }))
        }
        Ask::Section { line, width, step } => section(line, *width, *step, cloud, progress),
        Ask::Nearest { to } => {
            if !finite(to) {
                return Err("The nearest point is asked to [x, y, z].".into());
            }
            let mut best: Option<(f64, Value)> = None;
            each_point(cloud, [f64::MIN; 3], [f64::MAX; 3], progress, |c, i| {
                let Some(p) = c.world.get(i) else { return };
                let d = (0..3).map(|k| (p[k] - to[k]).powi(2)).sum::<f64>();
                if best.as_ref().is_none_or(|(b, _)| d < *b) {
                    best = Some((d, point_json(c, i)));
                }
            });
            let (d, mut point) = best.ok_or("The cloud has no points.")?;
            point["distance"] = json!(d.sqrt());
            Ok(point)
        }
        Ask::Classes => {
            let mut classes: BTreeMap<u8, u64> = BTreeMap::new();
            let mut count = 0u64;
            each_point(cloud, [f64::MIN; 3], [f64::MAX; 3], progress, |c, i| {
                *classes.entry(class_of(c, i)).or_default() += 1;
                count += 1;
            });
            let classes: Map<String, Value> = classes.into_iter().map(|(k, n)| (class_name(k), json!(n))).collect();
            Ok(json!({ "count": count, "classes": classes }))
        }
        Ask::Sample { min, max, polygon, z, count } => {
            if *count == 0 {
                return Err("A sample needs a \"count\" of at least 1.".into());
            }
            let asked = (*count).min(MOST_SAMPLE);
            let area = Area::of(min, max, polygon, z)?;
            let (lo, hi) = area.reach();
            let mut of = 0u64;
            each_point(cloud, lo, hi, &mut |p| progress(p * 0.5), |c, i| {
                if c.world.get(i).is_some_and(|p| area.has(*p)) {
                    of += 1;
                }
            });
            let take = (asked as u64).min(of);
            let mut points = Vec::new();
            let mut n = 0u64;
            each_point(cloud, lo, hi, &mut |p| progress(0.5 + p * 0.5), |c, i| {
                if c.world.get(i).is_some_and(|p| area.has(*p)) {
                    // Every point whose share of the way through crosses a step.
                    if of > 0 && (n + 1) * take / of > n * take / of && points.len() < asked {
                        points.push(point_json(c, i));
                    }
                    n += 1;
                }
            });
            Ok(json!({ "of": of, "asked": asked, "points": points }))
        }
    }
}

fn section(line: &[[f64; 2]], width: f64, step: f64, cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Result<Value, String> {
    if line.len() < 2 || line.len() > MOST_LINE || !line.iter().all(|p| finite(p)) {
        return Err(format!("A section's line is 2 to {MOST_LINE} points, each [x, y]."));
    }
    if !(width.is_finite() && width > 0.0 && width <= 1000.0 && step.is_finite() && step > 0.0) {
        return Err("A section needs a width above 0 and up to 1000 m, and a step above 0.".into());
    }
    let segments: Vec<([f64; 2], [f64; 2], f64, f64)> = {
        let mut at = 0.0;
        let mut out = Vec::new();
        for w in line.windows(2) {
            let len = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            if len > 0.0 {
                out.push((w[0], w[1], len, at));
                at += len;
            }
        }
        out
    };
    let length: f64 = segments.iter().map(|s| s.2).sum();
    if length <= 0.0 {
        return Err("The section's line has no length.".into());
    }
    let (rows, step, note) = section_rows(length, step);
    let half_w = width / 2.0;
    let lo = [0, 1].map(|k| line.iter().map(|p| p[k]).fold(f64::MAX, f64::min) - half_w);
    let hi = [0, 1].map(|k| line.iter().map(|p| p[k]).fold(f64::MIN, f64::max) + half_w);
    let mut all: Vec<Span> = (0..rows).map(|_| Span::default()).collect();
    let mut ground: Vec<Span> = (0..rows).map(|_| Span::default()).collect();
    each_point(cloud, [lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], progress, |c, i| {
        let Some(p) = c.world.get(i) else { return };
        // The nearest place on the line within half the width, as distance along it.
        let mut along: Option<(f64, f64)> = None;
        for (a, b, len, start) in &segments {
            let (dx, dy) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
            let t = (p[0] - a[0]) * dx + (p[1] - a[1]) * dy;
            if !(0.0..=*len).contains(&t) {
                continue;
            }
            let off = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs();
            if off <= half_w && along.is_none_or(|(o, _)| off < o) {
                along = Some((off, start + t));
            }
        }
        let Some((_, d)) = along else { return };
        let row = (d / step).round() as usize;
        if let (Some(span), Some(g)) = (all.get_mut(row), ground.get_mut(row)) {
            span.add(p[2]);
            if class_of(c, i) == 2 {
                g.add(p[2]);
            }
        }
    });
    let rows: Vec<Value> = (0..rows).map(|r| json!({ "along": r as f64 * step, "count": all[r].n, "lowest": all[r].low(), "highest": all[r].high(), "ground": ground[r].mean() })).collect();
    Ok(json!({ "length": length, "step": step, "width": width, "rows": rows, "note": note }))
}

/// How many rows a section `length` long has at `step`: the step is widened,
/// and that said, so there are at most `MOST_ROWS`.
fn section_rows(length: f64, step: f64) -> (usize, f64, String) {
    // Counted as a float: a count of steps can be past what usize holds
    // (2^32 on wasm32), and must not wrap to a small number.
    let (mut step, mut note) = (step, String::new());
    if (length / step).floor() + 1.0 > MOST_ROWS as f64 {
        step = length / (MOST_ROWS - 1) as f64;
        note = format!("The step was widened to {step:.3} m so the section has at most {MOST_ROWS} rows.");
    }
    let rows = ((length / step).floor() + 1.0).min(MOST_ROWS as f64) as usize;
    (rows, step, note)
}

#[cfg(test)]
mod section_tests {
    use super::*;

    #[test]
    fn a_section_far_longer_than_its_step_never_overflows_its_row_count() {
        // More steps than a count holds (2^32 on wasm32; here, past 2^64).
        let (rows, step, note) = section_rows(1e20, 1.0);
        assert!(rows <= MOST_ROWS && rows >= MOST_ROWS - 1, "{rows}");
        assert!(step > 1.0 && note.contains("widened"), "{step} {note}");
        let (rows, step, note) = section_rows(100.0, 1.0);
        assert_eq!((rows, step, note.as_str()), (101, 1.0, ""));
    }
}
