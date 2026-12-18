//! Tracking: a site over time. Progress against a design surface, zone by
//! zone; change between two scans; and the project's report.

use super::volume::inside;
use super::{Cloud, Grid, Outcome, Table};

/// The most zones a progress run takes, and its tolerance's bounds.
const MOST_ZONES: usize = 100;
const LEAST_TOLERANCE: f64 = 0.001;
const MOST_TOLERANCE: f64 = 10.0;

fn is_noise(class: Option<u8>) -> bool {
    matches!(class, Some(7 | 18))
}

/// Per zone, the share of a design surface's cells the scan reaches: a cell
/// counts when a point of the scan lies within the tolerance of the surface
/// in it. With the mean height of the scan over the surface in the zone.
pub fn progress(cloud: &dyn Cloud, zones: &[(String, Vec<[f64; 2]>)], tolerance: f64, surface: Option<&Grid>, label: &str, report: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if !(LEAST_TOLERANCE..=MOST_TOLERANCE).contains(&tolerance) {
        return Err(format!("A tolerance is from {LEAST_TOLERANCE} m to {MOST_TOLERANCE} m."));
    }
    let g = surface.ok_or("Progress needs its design surface: measure again from the surface.")?;
    g.check()?;
    if zones.is_empty() || zones.len() > MOST_ZONES {
        return Err(format!("Progress is measured in 1 to {MOST_ZONES} zones."));
    }
    // Each zone's cells (its box on the grid), and the window holding them all:
    // only the cells under the zones are kept, not a second copy of a large surface.
    let span = |v: f64, o: f64, n: usize| ((v - o) / g.cell).floor().clamp(0.0, n.saturating_sub(1) as f64) as usize;
    let far = [g.origin[0] + g.cols as f64 * g.cell, g.origin[1] + g.rows as f64 * g.cell];
    let rings: Vec<Vec<[f64; 3]>> = zones.iter().map(|(_, polygon)| polygon.iter().filter(|p| p.iter().all(|v| v.is_finite())).map(|p| [p[0], p[1], 0.0]).collect()).collect();
    let spans: Vec<Option<[usize; 4]>> = rings
        .iter()
        .map(|ring| {
            if ring.len() < 3 {
                return None;
            }
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for p in ring {
                for k in 0..2 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let overlaps = hi[0] >= g.origin[0] && hi[1] >= g.origin[1] && lo[0] <= far[0] && lo[1] <= far[1];
            overlaps.then(|| [span(lo[0], g.origin[0], g.cols), span(hi[0], g.origin[0], g.cols), span(lo[1], g.origin[1], g.rows), span(hi[1], g.origin[1], g.rows)])
        })
        .collect();
    let window = spans.iter().flatten().fold(None, |w: Option<[usize; 4]>, s| Some(w.map_or(*s, |w| [w[0].min(s[0]), w[1].max(s[1]), w[2].min(s[2]), w[3].max(s[3])])));
    let wide = window.map_or(0, |w| w[1] - w[0] + 1);
    let cells = window.map_or(0, |w| wide * (w[3] - w[2] + 1));
    let at = move |c: usize, r: usize| -> Option<usize> {
        let w = window?;
        ((w[0]..=w[1]).contains(&c) && (w[2]..=w[3]).contains(&r)).then(|| (r - w[2]) * wide + (c - w[0]))
    };
    // Each cell: reached, and the sum and count of the scan's heights over the surface.
    let mut reached = vec![false; cells];
    let mut above = vec![(0.0f64, 0u32); cells];
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    if let Some(w) = window {
        let lo = [g.origin[0] + w[0] as f64 * g.cell, g.origin[1] + w[2] as f64 * g.cell, f64::MIN];
        let hi = [g.origin[0] + (w[1] + 1) as f64 * g.cell, g.origin[1] + (w[3] + 1) as f64 * g.cell, f64::MAX];
        cloud.each_in(lo, hi, &mut |c| {
            for (i, p) in c.world.iter().enumerate() {
                if is_noise(c.class.get(i).copied()) {
                    continue;
                }
                let (Some((cc, rr)), Some(design)) = (g.cell_of(p[0], p[1]), g.sample(p[0], p[1])) else {
                    continue;
                };
                let Some(k) = at(cc, rr) else {
                    continue;
                };
                let d = p[2] - f64::from(design);
                if d.abs() <= tolerance {
                    if let Some(r) = reached.get_mut(k) {
                        *r = true;
                    }
                }
                if let Some(a) = above.get_mut(k) {
                    a.0 += d;
                    a.1 += 1;
                }
            }
            seen += c.world.len() as u64;
            let done = (seen as f64 / total) as f32;
            if done - told >= 0.05 {
                told = done;
                report(done.min(1.0));
            }
            true
        });
    }
    let mut rows = Vec::with_capacity(zones.len());
    let mut words = Vec::with_capacity(zones.len());
    for (((name, _), ring), zone) in zones.iter().zip(&rings).zip(&spans) {
        let (mut design, mut got, mut sum, mut count) = (0u64, 0u64, 0.0f64, 0u64);
        if let Some([c0, c1, r0, r1]) = *zone {
            for r in r0..=r1 {
                for c in c0..=c1 {
                    let [x, y] = g.centre(c, r);
                    if g.get(c, r).is_none() || !inside(x, y, ring) {
                        continue;
                    }
                    design += 1;
                    let Some(k) = at(c, r) else {
                        continue;
                    };
                    got += u64::from(reached.get(k).copied().unwrap_or(false));
                    if let Some((s, n)) = above.get(k) {
                        sum += s;
                        count += u64::from(*n);
                    }
                }
            }
        }
        // With no point of the scan over its design, a zone was not looked at: nothing is known of it.
        let share = if design > 0 && count > 0 { format!("{:.1}%", 100.0 * got as f64 / design as f64) } else { "not known".to_string() };
        let mean = if count > 0 { format!("{:+.3}", sum / count as f64) } else { String::new() };
        words.push(if design > 0 && count == 0 { format!("{name} not known (no points of the scan there)") } else { format!("{name} {share}") });
        rows.push(vec![name.clone(), design.to_string(), got.to_string(), share, mean]);
    }
    let what = if label.is_empty() { "the design surface".to_string() } else { label.to_string() };
    let message = format!("Progress against {what}, within ±{tolerance} m: {}.", words.join(", "));
    let table = Table { title: "Progress".into(), columns: ["Zone", "Design cells", "Reached", "Share", "Scan above the design (m)"].map(String::from).to_vec(), rows };
    Ok(Outcome { message, tables: vec![table], ..Outcome::default() })
}

/// The most voxels an occupancy holds, how near (in plan) the other scan's
/// points must be for a place to count as covered (at least 20 cm, or four
/// voxels), and the most voxels one axis may span (keys pack three 21-bit
/// indexes).
pub const MOST_OCCUPANCY: usize = 2_000_000;
const COVER_REACH: f64 = 0.2;
const AXIS: i64 = 1 << 21;
/// The most voxels the coverage reaches (40 voxels of the finest, 5 mm).
const REACH_MOST: i64 = 40;

/// A cloud's occupancy: the voxels of side `voxel` its points fill, and
/// the columns of voxels (in plan) holding any of them, counted from
/// `origin`; both sorted.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Occupancy {
    pub origin: [f64; 3],
    pub voxel: f64,
    #[serde(with = "packed")]
    pub filled: Vec<u64>,
    #[serde(with = "packed")]
    pub covered: Vec<u64>,
}

/// Keys travel as base64 of little-endian u64s, with their count.
mod packed {
    use super::MOST_OCCUPANCY;
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    struct Packed {
        n: usize,
        data: String,
    }

    pub fn serialize<S: Serializer>(keys: &[u64], s: S) -> Result<S::Ok, S::Error> {
        let mut bytes = Vec::with_capacity(keys.len() * 8);
        for k in keys {
            bytes.extend_from_slice(&k.to_le_bytes());
        }
        Packed { n: keys.len(), data: crate::analysis::grid::encode(&bytes) }.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u64>, D::Error> {
        let p = Packed::deserialize(d)?;
        if p.n > MOST_OCCUPANCY {
            return Err(D::Error::custom("The occupancy holds too many voxels."));
        }
        let bytes = crate::analysis::grid::decode(&p.data, p.n * 8).map_err(|_| D::Error::custom("The occupancy could not be read."))?;
        let mut keys: Vec<u64> = bytes.chunks_exact(8).map(|c| u64::from_le_bytes(<[u8; 8]>::try_from(c).unwrap_or([0; 8]))).collect();
        if !keys.windows(2).all(|w| w[0] <= w[1]) {
            keys.sort_unstable();
        }
        Ok(keys)
    }
}

impl Occupancy {
    /// A voxel's key, when it lies within reach of the origin.
    fn key(&self, i: i64, j: i64, k: i64) -> Option<u64> {
        ((0..AXIS).contains(&i) && (0..AXIS).contains(&j) && (0..AXIS).contains(&k)).then(|| ((i as u64) << 42) | ((j as u64) << 21) | k as u64)
    }

    /// A point's voxel. Far outside the grid it stays far outside (past any
    /// reach), so a place west or south of the cloud never lands on its edge.
    fn index(&self, p: [f64; 3]) -> [i64; 3] {
        [0, 1, 2].map(|a| ((p[a] - self.origin[a]) / self.voxel).floor().clamp(-(REACH_MOST + 64) as f64, (AXIS + REACH_MOST + 64) as f64) as i64)
    }

    fn cover_key(&self, ci: i64, cj: i64) -> Option<u64> {
        (ci >= 0 && cj >= 0 && ci < AXIS && cj < AXIS).then(|| ((ci as u64) << 32) | cj as u64)
    }

    /// Whether any key from `lo` to `hi` is in a sorted list: one search.
    fn any_between(keys: &[u64], lo: u64, hi: u64) -> bool {
        keys.get(keys.partition_point(|k| *k < lo)).is_some_and(|k| *k <= hi)
    }

    /// Whether a point lies within a voxel of where this cloud has points.
    /// A column's three voxels lie together in the list: nine searches.
    pub fn holds(&self, p: [f64; 3]) -> bool {
        let [i, j, k] = self.index(p);
        let (k0, k1) = ((k - 1).max(0), (k + 1).min(AXIS - 1));
        k0 <= k1 && (-1..=1).any(|di| (-1..=1).any(|dj| matches!((self.key(i + di, j + dj, k0), self.key(i + di, j + dj, k1)), (Some(lo), Some(hi)) if Self::any_between(&self.filled, lo, hi))))
    }

    /// Whether this cloud has points near a place in plan (within about its
    /// spacing: 20 cm, or four voxels when they are larger), at any height.
    /// A row of columns lies together in the list: one search a row.
    pub fn covers(&self, p: [f64; 3]) -> bool {
        let r = (COVER_REACH.max(4.0 * self.voxel) / self.voxel).ceil().clamp(1.0, REACH_MOST as f64) as i64;
        let [i, j, _] = self.index(p);
        let (j0, j1) = ((j - r).max(0), (j + r).min(AXIS - 1));
        j0 <= j1 && (-r..=r).any(|di| matches!((self.cover_key(i + di, j0), self.cover_key(i + di, j1)), (Some(lo), Some(hi)) if Self::any_between(&self.covered, lo, hi)))
    }
}

/// A cloud's occupancy at a voxel's size (noise left out).
pub fn occupancy(cloud: &dyn Cloud, voxel: f64, report: &mut dyn FnMut(f32)) -> Result<Occupancy, String> {
    let mut found = Occupancy::default();
    let (filled, covered) = occupy(cloud, voxel, &mut found, &mut |_| {}, report)?;
    found.filled = filled;
    found.covered = covered;
    Ok(found)
}

/// Fill an occupancy's origin and voxel from the cloud's box, and gather its
/// keys, handing each point to `each` as it goes.
fn occupy(cloud: &dyn Cloud, voxel: f64, into: &mut Occupancy, each: &mut dyn FnMut([f64; 3]), report: &mut dyn FnMut(f32)) -> Result<(Vec<u64>, Vec<u64>), String> {
    if !(0.005..=5.0).contains(&voxel) {
        return Err("A change is looked for within 1 cm to 10 m.".into());
    }
    let (lo, hi) = cloud.bounds().ok_or("The cloud has no points.")?;
    let origin = [0, 1, 2].map(|a| lo[a] - 2.0 * voxel);
    if (0..3).any(|a| (hi[a] - origin[a]) / voxel >= (AXIS - 4) as f64) {
        return Err(format!("The scan spans too far for a {voxel} m voxel: use a larger tolerance, or clip the scans."));
    }
    *into = Occupancy { origin, voxel, filled: Vec::new(), covered: Vec::new() };
    let (mut filled, mut covered) = (std::collections::HashSet::new(), std::collections::HashSet::new());
    let mut too_many = false;
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each(&mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) {
                continue;
            }
            each(*p);
            let [a, b, k] = into.index(*p);
            if let Some(key) = into.key(a, b, k) {
                filled.insert(key);
            }
            if let Some(key) = into.cover_key(a, b) {
                covered.insert(key);
            }
            if filled.len() > MOST_OCCUPANCY {
                too_many = true;
                return false;
            }
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            report(done.min(1.0));
        }
        true
    });
    if too_many {
        return Err(format!("The scan fills more than {MOST_OCCUPANCY} voxels of {voxel} m: use a larger tolerance, or clip the scans."));
    }
    let (mut filled, mut covered): (Vec<u64>, Vec<u64>) = (filled.into_iter().collect(), covered.into_iter().collect());
    filled.sort_unstable();
    covered.sort_unstable();
    Ok((filled, covered))
}

/// One scan against another's occupancy: each point unchanged (within a
/// voxel of the other's points), changed (the other covers the place but has
/// nothing there), or not covered; changed points gathered into clusters
/// (boxes of `kind`); with this scan's own occupancy when asked for.
#[allow(clippy::too_many_arguments)]
pub fn compare(cloud: &dyn Cloud, name: &str, other_name: &str, kind: &str, other: Option<&Occupancy>, own: bool, report: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    use super::extract::{clusters, measure, Voxel, Voxels, LEAST_CLUSTER, MOST_BOXES, MOST_VOXELS, VOXEL};
    let other = other.ok_or("The other scan's occupancy did not come along: run change detection again.")?;
    if !(other.voxel.is_finite() && other.voxel > 0.0) || !other.origin.iter().all(|v| v.is_finite()) {
        return Err("The other scan's occupancy is damaged.".into());
    }
    let (mut unchanged, mut changed, mut uncovered) = (0u64, 0u64, 0u64);
    let mut voxels: Voxels = Voxels::new();
    let mut too_many = false;
    let mut look = |p: [f64; 3]| {
        if other.holds(p) {
            unchanged += 1;
        } else if other.covers(p) {
            changed += 1;
            let key = ((p[0] / VOXEL).floor() as i64, (p[1] / VOXEL).floor() as i64, (p[2] / VOXEL).floor() as i64);
            if voxels.len() >= MOST_VOXELS && !voxels.contains_key(&key) {
                too_many = true;
                return;
            }
            let v = voxels.entry(key).or_insert(Voxel { count: 0, lo: p, hi: p, low: p[2], high: p[2] });
            v.count += 1;
            for a in 0..3 {
                v.lo[a] = v.lo[a].min(p[a]);
                v.hi[a] = v.hi[a].max(p[a]);
            }
        } else {
            uncovered += 1;
        }
    };
    let mut mine = Occupancy::default();
    if own {
        let (filled, covered) = occupy(cloud, other.voxel, &mut mine, &mut look, report)?;
        mine.filled = filled;
        mine.covered = covered;
    } else {
        let total = cloud.count().max(1) as f64;
        let (mut seen, mut told) = (0u64, 0.0f32);
        cloud.each(&mut |c| {
            for (i, p) in c.world.iter().enumerate() {
                if !is_noise(c.class.get(i).copied()) {
                    look(*p);
                }
            }
            seen += c.world.len() as u64;
            let done = (seen as f64 / total) as f32;
            if done - told >= 0.05 {
                told = done;
                report(done.min(1.0));
            }
            true
        });
    }
    if too_many {
        return Err(format!("More than {MOST_VOXELS} half-metre voxels of {name} changed: is the tolerance below the scans' noise? Try a larger one."));
    }
    let mut boxes = Vec::new();
    for members in clusters(&voxels) {
        let Some((points, lo, hi, _, width)) = measure(&voxels, &members, |_| true) else {
            continue;
        };
        if points >= LEAST_CLUSTER {
            let size = [0, 1, 2].map(|a| (hi[a] - lo[a]).max(0.1));
            boxes.push(super::inspect::FoundBox { center: [0, 1, 2].map(|a| (lo[a] + hi[a]) * 0.5), size, height: size[2], points, kind: kind.into(), width });
        }
    }
    boxes.sort_by(|a, b| b.points.cmp(&a.points).then(a.center[0].total_cmp(&b.center[0])));
    let clusters_found = boxes.len();
    boxes.truncate(MOST_BOXES);
    let message = format!("{name} against {other_name}: {changed} points {kind} in {clusters_found} clusters, {unchanged} unchanged, {uncovered} where {other_name} has no points.");
    Ok(Outcome { message, boxes, change: Some([unchanged, changed, uncovered, clusters_found as u64]), occupancy: own.then_some(mine), ..Outcome::default() })
}

/// Text made safe to put in HTML.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Whether a picture handed over is a PNG as base64 (and nothing else).
pub fn png_data_url(picture: &str) -> bool {
    picture.len() <= 20_000_000 && picture.strip_prefix("data:image/png;base64,").is_some_and(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'/' || c == b'='))
}

/// A chart as an inline SVG: its line (broken where unknown), its axes' names and ranges.
pub fn chart_svg(chart: &super::chart::Chart) -> String {
    let (w, h, pad) = (640.0f64, 220.0f64, 40.0f64);
    let known: Vec<[f64; 2]> = chart.line.iter().copied().filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
    if known.len() < 2 {
        return String::new();
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &known {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let span = [(hi[0] - lo[0]).max(1e-9), (hi[1] - lo[1]).max(1e-9)];
    let at = |p: [f64; 2]| ((pad + (p[0] - lo[0]) / span[0] * (w - 2.0 * pad)), (h - pad - (p[1] - lo[1]) / span[1] * (h - 2.0 * pad)));
    let mut runs: Vec<Vec<String>> = vec![Vec::new()];
    for (k, p) in chart.line.iter().enumerate() {
        if chart.breaks.contains(&k) {
            runs.push(Vec::new());
        }
        if p[0].is_finite() && p[1].is_finite() {
            let (x, y) = at(*p);
            if let Some(run) = runs.last_mut() {
                run.push(format!("{x:.1},{y:.1}"));
            }
        }
    }
    let lines: String = runs.iter().filter(|r| r.len() >= 2).map(|r| format!("<polyline fill=\"none\" stroke=\"#3b6fd8\" stroke-width=\"1.5\" points=\"{}\"/>", r.join(" "))).collect();
    format!(
        "<svg viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\" role=\"img\" aria-label=\"{title}\"><rect x=\"{pad}\" y=\"{pad}\" width=\"{iw}\" height=\"{ih}\" fill=\"none\" stroke=\"#ccc\"/>{lines}<text x=\"{pad}\" y=\"{ty}\" font-size=\"11\">{x}: {x0:.2} to {x1:.2}</text><text x=\"4\" y=\"{pad}\" font-size=\"11\">{y}: {y0:.2} to {y1:.2}</text></svg>",
        title = escape(&chart.title),
        iw = w - 2.0 * pad,
        ih = h - 2.0 * pad,
        ty = h - 10.0,
        x = escape(&chart.x),
        y = escape(&chart.y),
        x0 = lo[0],
        x1 = hi[0],
        y0 = lo[1],
        y1 = hi[1],
    )
}
