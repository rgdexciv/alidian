//! Extraction: things pulled out of the points. Here, what Inventory and
//! Encroachment share (a zone, the ground under it, the points standing
//! above that ground gathered into clusters) and the inventory itself:
//! poles, signs and trees told apart by their shape.

use super::inspect::FoundBox;
use super::volume::inside;
use super::{Cloud, Grid, Outcome, Table};
use std::collections::HashMap;

/// The voxels standing points are gathered in, the fewest points a cluster
/// keeps, the most voxels and boxes, and the widest zone.
pub(crate) const VOXEL: f64 = 0.5;
pub(crate) const LEAST_CLUSTER: u64 = 5;
pub(crate) const MOST_VOXELS: usize = 2_000_000;
pub(crate) const MOST_BOXES: usize = 500;
pub(crate) const MOST_ZONE_SIDE: f64 = 5000.0;

pub(crate) fn is_noise(class: Option<u8>) -> bool {
    matches!(class, Some(7 | 18))
}

/// A zone checked: its outline (z left at 0) and its box in plan.
pub(crate) fn zone(polygon: &[[f64; 2]]) -> Result<(Vec<[f64; 3]>, [f64; 2], [f64; 2]), String> {
    if polygon.len() < 3 || polygon.iter().flatten().any(|v| !v.is_finite()) {
        return Err("A zone is a polygon of three corners or more.".into());
    }
    let ring: Vec<[f64; 3]> = polygon.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in polygon {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if hi[0] - lo[0] > MOST_ZONE_SIDE || hi[1] - lo[1] > MOST_ZONE_SIDE {
        return Err(format!("A zone is at most {MOST_ZONE_SIDE} m a side: draw a smaller one."));
    }
    Ok((ring, lo, hi))
}

/// The ground under a zone: a DTM, else the lowest point in each 2 m cell.
pub(crate) struct ZoneGround<'a> {
    dtm: Option<&'a Grid>,
    local: Option<Grid>,
}

impl ZoneGround<'_> {
    pub(crate) fn at(&self, x: f64, y: f64) -> Option<f64> {
        match (self.dtm, &self.local) {
            (Some(g), _) => g.sample(x, y).map(f64::from),
            (None, Some(g)) => g.cell_of(x, y).and_then(|(c, r)| g.get(c, r)).map(f64::from),
            _ => None,
        }
    }

    /// The ground in words, for messages.
    pub(crate) fn words(&self) -> &'static str {
        if self.dtm.is_some() {
            "the DTM"
        } else {
            "the ground"
        }
    }
}

pub(crate) fn zone_ground<'a>(cloud: &dyn Cloud, lo: [f64; 2], hi: [f64; 2], ground: Option<&'a Grid>) -> Result<ZoneGround<'a>, String> {
    if let Some(g) = ground {
        g.check()?;
        return Ok(ZoneGround { dtm: Some(g), local: None });
    }
    let mut g = Grid::new(lo, hi, 2.0)?;
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) {
                continue;
            }
            if let Some((cc, rr)) = g.cell_of(p[0], p[1]) {
                let low = g.get(cc, rr).unwrap_or(f32::INFINITY);
                if (p[2] as f32) < low {
                    g.set(cc, rr, p[2] as f32);
                }
            }
        }
        true
    });
    Ok(ZoneGround { dtm: None, local: Some(g) })
}

/// A voxel of standing points: how many, their box, and the least and most
/// any stands above the ground.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Voxel {
    pub count: u64,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub low: f64,
    pub high: f64,
}

pub(crate) type Voxels = HashMap<(i64, i64, i64), Voxel>;

/// The points inside a zone standing more than \`above\` over the ground (noise
/// left out), gathered in half-metre voxels; refused past 2 million voxels.
pub(crate) fn standing(cloud: &dyn Cloud, name: &str, ring: &[[f64; 3]], lo: [f64; 2], hi: [f64; 2], ground: &ZoneGround, above: f64, progress: &mut dyn FnMut(f32)) -> Result<Voxels, String> {
    let mut voxels: Voxels = HashMap::new();
    let mut too_many = false;
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(p[0], p[1], ring) {
                continue;
            }
            let Some(h) = ground.at(p[0], p[1]).map(|z| p[2] - z) else {
                continue;
            };
            if h <= above {
                continue;
            }
            let key = ((p[0] / VOXEL).floor() as i64, (p[1] / VOXEL).floor() as i64, (p[2] / VOXEL).floor() as i64);
            if voxels.len() >= MOST_VOXELS && !voxels.contains_key(&key) {
                too_many = true;
                return false;
            }
            let v = voxels.entry(key).or_insert(Voxel { count: 0, lo: *p, hi: *p, low: h, high: h });
            v.count += 1;
            for k in 0..3 {
                v.lo[k] = v.lo[k].min(p[k]);
                v.hi[k] = v.hi[k].max(p[k]);
            }
            v.low = v.low.min(h);
            v.high = v.high.max(h);
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            progress(done.min(1.0));
        }
        true
    });
    if too_many {
        return Err(format!("More than {MOST_VOXELS} half-metre voxels stand that high in {name}: raise the height, or draw a smaller zone."));
    }
    Ok(voxels)
}

/// Touching voxels (26 ways) as clusters, each a list of its voxels.
pub(crate) fn clusters(voxels: &Voxels) -> Vec<Vec<(i64, i64, i64)>> {
    let mut keys: Vec<(i64, i64, i64)> = voxels.keys().copied().collect();
    keys.sort_unstable();
    let mut done = std::collections::HashSet::with_capacity(keys.len());
    let mut out = Vec::new();
    for start in keys {
        if !done.insert(start) {
            continue;
        }
        let (mut stack, mut members) = (vec![start], Vec::new());
        while let Some(k) = stack.pop() {
            members.push(k);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let next = (k.0 + dx, k.1 + dy, k.2 + dz);
                        if voxels.contains_key(&next) && done.insert(next) {
                            stack.push(next);
                        }
                    }
                }
            }
        }
        out.push(members);
    }
    out
}

/// A cluster's points, box, height above the ground, and width (its larger
/// side in plan) over the voxels that \`keep\` lets in.
pub(crate) fn measure(voxels: &Voxels, members: &[(i64, i64, i64)], keep: impl Fn(&Voxel) -> bool) -> Option<(u64, [f64; 3], [f64; 3], f64, f64)> {
    let (mut points, mut lo, mut hi, mut height) = (0u64, [f64::MAX; 3], [f64::MIN; 3], f64::MIN);
    for v in members.iter().filter_map(|k| voxels.get(k)).filter(|v| keep(v)) {
        points += v.count;
        for a in 0..3 {
            lo[a] = lo[a].min(v.lo[a]);
            hi[a] = hi[a].max(v.hi[a]);
        }
        height = height.max(v.high);
    }
    (points > 0).then(|| (points, lo, hi, height, (hi[0] - lo[0]).max(hi[1] - lo[1])))
}

/// What a standing cluster looks like it is, by its shape: a tree (at least
/// 2 m tall and 1.5 m wide), a sign (a post at most 0.4 m wide whose top
/// third is at least twice as wide, and 0.4 m or more), a pole (at least 2 m
/// tall, at most 0.6 m wide), else an object.
fn kind_of(height: f64, width: f64, lower: f64, upper: f64) -> &'static str {
    if height >= 2.0 && width >= 1.5 {
        "tree"
    } else if height >= 1.5 && lower <= 0.4 && upper >= 0.4 && upper >= 2.0 * lower {
        "sign"
    } else if height >= 2.0 && width <= 0.6 {
        "pole"
    } else {
        "object"
    }
}

/// Poles, signs and trees standing more than \`above\` over the ground in a
/// zone, as boxes with their kind, height and width.
pub fn inventory(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], above: f64, ground: Option<&Grid>, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let (ring, lo, hi) = zone(polygon)?;
    if !(0.0..=100.0).contains(&above) {
        return Err("Things are found from 0 to 100 m above the ground.".into());
    }
    let ground = zone_ground(cloud, lo, hi, ground)?;
    let voxels = standing(cloud, name, &ring, lo, hi, &ground, above, progress)?;
    let mut found = Vec::new();
    for members in clusters(&voxels) {
        let Some((points, blo, bhi, height, width)) = measure(&voxels, &members, |_| true) else {
            continue;
        };
        if points < LEAST_CLUSTER {
            continue;
        }
        let lower = measure(&voxels, &members, |v| v.low <= height / 3.0).map_or(0.0, |m| m.4);
        let upper = measure(&voxels, &members, |v| v.high >= height * 2.0 / 3.0).map_or(0.0, |m| m.4);
        let kind = kind_of(height, width, lower, upper);
        let center = [0, 1, 2].map(|a| (blo[a] + bhi[a]) * 0.5);
        let size = [0, 1, 2].map(|a| (bhi[a] - blo[a]).max(0.1));
        found.push(FoundBox { center, size, height, points, kind: kind.into(), width });
    }
    found.sort_by(|a, b| b.points.cmp(&a.points).then(a.center[0].total_cmp(&b.center[0])));
    found.truncate(MOST_BOXES);
    let count = |k: &str| found.iter().filter(|b| b.kind == k).count();
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let others = count("object");
    let mut message = format!("{name}: {}, {}, {}", plural(count("pole"), "pole", "poles"), plural(count("sign"), "sign", "signs"), plural(count("tree"), "tree", "trees"));
    if others > 0 {
        message.push_str(&format!(" and {}", plural(others, "other object", "other objects")));
    }
    message.push_str(&format!(" standing more than {above} m above {}.", ground.words()));
    let rows = found.iter().enumerate().map(|(k, b)| vec![format!("{}", k + 1), b.kind.clone(), format!("{:.2}", b.height), format!("{:.2}", b.width), format!("{:.2}", b.center[0]), format!("{:.2}", b.center[1]), b.points.to_string()]).collect();
    let table = Table { title: "Inventory".into(), columns: ["Thing", "Kind", "Height (m)", "Width (m)", "X", "Y", "Points"].map(String::from).to_vec(), rows };
    Ok(Outcome { message, tables: vec![table], boxes: found, ..Outcome::default() })
}

/// Where the ground steps between `low` and `high` metres within two cells
/// (across the step, both ways), with level ground beyond it on each side
/// (a ramp's sides slope as it does), thinned and traced into lines at
/// least a metre long, each with its mean step.
pub fn curbs(grid: &Grid, low: f64, high: f64) -> Result<Vec<(Vec<[f64; 3]>, f64)>, String> {
    if !(0.01..=2.0).contains(&low) || !(0.01..=2.0).contains(&high) || low >= high {
        return Err("A curb's step is from 1 cm to 2 m, its least below its most.".into());
    }
    grid.check()?;
    let (cols, rows) = (grid.cols, grid.rows);
    let z = |c: i64, r: i64| -> Option<f64> { (c >= 0 && r >= 0).then(|| grid.get(c as usize, r as usize)).flatten().map(f64::from) };
    let mut mask = vec![false; cols * rows];
    let mut steps = vec![0.0f64; cols * rows];
    for r in 0..rows as i64 {
        for c in 0..cols as i64 {
            for (dc, dr) in [(1i64, 0i64), (0, 1)] {
                let (Some(a), Some(b)) = (z(c - dc, r - dr), z(c + dc, r + dr)) else {
                    continue;
                };
                let step = (b - a).abs();
                if !(low..=high).contains(&step) {
                    continue;
                }
                // Level beyond the step on both sides.
                let level = |near: Option<f64>, far: Option<f64>| matches!((near, far), (Some(n), Some(f)) if (n - f).abs() < step / 3.0);
                if !level(z(c - dc, r - dr), z(c - 3 * dc, r - 3 * dr)) || !level(z(c + dc, r + dr), z(c + 3 * dc, r + 3 * dr)) {
                    continue;
                }
                let k = r as usize * cols + c as usize;
                if let (Some(m), Some(s)) = (mask.get_mut(k), steps.get_mut(k)) {
                    *m = true;
                    *s = s.max(step);
                }
            }
        }
    }
    let least = ((1.0 / grid.cell).ceil() as usize).clamp(3, 1000);
    let mut out = Vec::new();
    for path in super::edges::traced(mask, cols, rows, least, 5000) {
        let found: Vec<f64> = path.iter().filter_map(|(c, r)| steps.get(r * cols + c).copied()).filter(|s| *s > 0.0).collect();
        let mean = if found.is_empty() { 0.0 } else { found.iter().sum::<f64>() / found.len() as f64 };
        let plan: Vec<[f64; 2]> = path.iter().map(|(c, r)| grid.centre(*c, *r)).collect();
        let kept = super::contour::simplify(&plan, grid.cell * 0.25);
        let line: Vec<[f64; 3]> = kept.iter().filter_map(|p| grid.at(p[0], p[1]).map(|z| [p[0], p[1], f64::from(z)])).collect();
        let length: f64 = line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        if line.len() >= 2 && length >= 1.0 && mean > 0.0 {
            out.push((line, mean));
        }
    }
    Ok(out)
}
