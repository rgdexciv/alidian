//! Extraction: things pulled out of the points. Here, what Inventory and
//! Encroachment share (a zone, the ground under it, the points standing
//! above that ground gathered into clusters) and the inventory itself:
//! poles, signs and trees told apart by their shape.

use super::classify::eigen_sym3;
use super::inspect::{least_axis, FoundBox};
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

/// The ground under a zone: a DTM (and its name), else the lowest point in each 2 m cell.
pub(crate) struct ZoneGround<'a> {
    dtm: Option<&'a Grid>,
    label: String,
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

    /// The ground in words, for messages: the DTM's name when it is one.
    pub(crate) fn words(&self) -> String {
        match (self.dtm, self.label.is_empty()) {
            (Some(_), false) => self.label.clone(),
            (Some(_), true) => "the DTM".into(),
            (None, _) => "the ground".into(),
        }
    }
}

pub(crate) fn zone_ground<'a>(cloud: &dyn Cloud, lo: [f64; 2], hi: [f64; 2], ground: Option<&'a Grid>, label: &str) -> Result<ZoneGround<'a>, String> {
    if let Some(g) = ground {
        g.check()?;
        return Ok(ZoneGround { dtm: Some(g), label: label.into(), local: None });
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
    Ok(ZoneGround { dtm: None, label: String::new(), local: Some(g) })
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

/// What a zone held: its points (noise left out), and those with no ground under them.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ZoneCounts {
    pub inside: u64,
    pub unground: u64,
}

/// What a finder could not measure or draw, in words (empty when nothing).
pub(crate) fn left_unsaid(found: usize, counts: &ZoneCounts) -> String {
    let mut out = String::new();
    if found > MOST_BOXES {
        out.push_str(&format!(" {found} found: the {MOST_BOXES} with the most points are drawn."));
    }
    if counts.unground > 0 {
        out.push_str(&format!(" {} points in the zone had no ground under them and were not measured.", counts.unground));
    }
    out
}

/// The points inside a zone standing more than `above` over the ground (noise
/// left out), gathered in half-metre voxels; refused past 2 million voxels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn standing(cloud: &dyn Cloud, name: &str, ring: &[[f64; 3]], lo: [f64; 2], hi: [f64; 2], ground: &ZoneGround, above: f64, progress: &mut dyn FnMut(f32)) -> Result<(Voxels, ZoneCounts), String> {
    let mut voxels: Voxels = HashMap::new();
    let mut counts = ZoneCounts::default();
    let mut too_many = false;
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(p[0], p[1], ring) {
                continue;
            }
            counts.inside += 1;
            let Some(h) = ground.at(p[0], p[1]).map(|z| p[2] - z) else {
                counts.unground += 1;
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
    if counts.inside == 0 {
        return Err(format!("No point of the cloud lies in {name}."));
    }
    if counts.unground == counts.inside {
        return Err(format!("None of the {} points in {name} has ground under it: the DTM does not reach the zone.", counts.inside));
    }
    Ok((voxels, counts))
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
/// side in plan) over the voxels that `keep` lets in.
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

/// Poles, signs and trees standing more than `above` over the ground in a
/// zone, as boxes with their kind, height and width.
#[allow(clippy::too_many_arguments)]
pub fn inventory(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], above: f64, ground: Option<&Grid>, ground_label: &str, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let (ring, lo, hi) = zone(polygon)?;
    if !(0.0..=100.0).contains(&above) {
        return Err("Things are found from 0 to 100 m above the ground.".into());
    }
    let ground = zone_ground(cloud, lo, hi, ground, ground_label)?;
    let (voxels, counts) = standing(cloud, name, &ring, lo, hi, &ground, above, progress)?;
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
    let all = found.len();
    let count = |k: &str| found.iter().filter(|b| b.kind == k).count();
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let others = count("object");
    let mut message = format!("{name}: {}, {}, {}", plural(count("pole"), "pole", "poles"), plural(count("sign"), "sign", "signs"), plural(count("tree"), "tree", "trees"));
    if others > 0 {
        message.push_str(&format!(" and {}", plural(others, "other object", "other objects")));
    }
    message.push_str(&format!(" standing more than {above} m above {}.", ground.words()));
    message.push_str(&left_unsaid(all, &counts));
    found.truncate(MOST_BOXES);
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

/// A line or polygon found in the points: its kind (wire, wall, floor, roof),
/// its corners, whether it closes, and figures kept with it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FoundShape {
    pub kind: String,
    pub points: Vec<[f64; 3]>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub values: Vec<(String, f64)>,
}

/// A wire's spread along it against across it in plan, its least length,
/// the gap across that parts two wires, and the most points gathered.
const WIRE_RATIO: f64 = 20.0;
const LEAST_WIRE: f64 = 10.0;
const WIRE_GAP: f64 = 0.25;
const MOST_WIRE_POINTS: usize = 2_000_000;

/// Three equations in three unknowns, by elimination with pivoting.
fn solve3(mut a: [[f64; 3]; 3], mut b: [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let pivot = (col..3).max_by(|x, y| a[*x][col].abs().total_cmp(&a[*y][col].abs()))?;
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        b.swap(col, pivot);
        for row in col + 1..3 {
            let f = a[row][col] / a[col][col];
            for k in col..3 {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let rest: f64 = (row + 1..3).map(|k| a[row][k] * x[k]).sum();
        x[row] = (b[row] - rest) / a[row][row];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// The way points run in plan (a unit vector) and their middle.
fn plan_axis(points: &[[f64; 3]]) -> Option<([f64; 2], [f64; 2], f64, f64)> {
    let n = points.len() as f64;
    if points.len() < 2 {
        return None;
    }
    let m = points.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    for p in points {
        let (dx, dy) = (p[0] - m[0], p[1] - m[1]);
        xx += dx * dx / n;
        xy += dx * dy / n;
        yy += dy * dy / n;
    }
    let half = (xx + yy) * 0.5;
    let root = ((xx - yy) * (xx - yy) * 0.25 + xy * xy).sqrt();
    let (most, least) = (half + root, (half - root).max(0.0));
    let d = if xy.abs() > 1e-12 { [most - yy, xy] } else if xx >= yy { [1.0, 0.0] } else { [0.0, 1.0] };
    let len = d[0].hypot(d[1]);
    (len > 0.0).then(|| ([d[0] / len, d[1] / len], m, most.sqrt(), least.sqrt()))
}

/// A wire's heights along it: z = z0 + k (cosh((s - s0) / k) - 1), fitted to
/// (s, z) by Gauss and Newton from the parabola that fits them; none when
/// they do not hang (the parabola opens downward or is flat).
fn catenary(points: &[[f64; 2]]) -> Option<[f64; 3]> {
    let (mut m, mut v) = ([[0.0; 3]; 3], [0.0; 3]);
    for p in points {
        let row = [1.0, p[0], p[0] * p[0]];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            v[i] += row[i] * p[1];
        }
    }
    let [a, b, c] = solve3(m, v)?;
    if !(c > 1e-7) {
        return None;
    }
    let mut x = [a - b * b / (4.0 * c), -b / (2.0 * c), 1.0 / (2.0 * c)];
    let cost = |x: &[f64; 3]| -> f64 { points.iter().map(|p| (x[0] + x[2] * ((((p[0] - x[1]) / x[2]).clamp(-50.0, 50.0)).cosh() - 1.0) - p[1]).powi(2)).sum() };
    let mut now = cost(&x);
    for _ in 0..30 {
        let (mut jtj, mut jtr) = ([[0.0; 3]; 3], [0.0; 3]);
        for p in points {
            let u = ((p[0] - x[1]) / x[2]).clamp(-50.0, 50.0);
            let r = x[0] + x[2] * (u.cosh() - 1.0) - p[1];
            let j = [1.0, -u.sinh(), (u.cosh() - 1.0) - u * u.sinh()];
            for i in 0..3 {
                for k in 0..3 {
                    jtj[i][k] += j[i] * j[k];
                }
                jtr[i] -= j[i] * r;
            }
        }
        let Some(step) = solve3(jtj, jtr) else {
            break;
        };
        let mut scale = 1.0;
        let mut moved = false;
        for _ in 0..10 {
            let next = [x[0] + scale * step[0], x[1] + scale * step[1], x[2] + scale * step[2]];
            if next[2] > 0.0 && next.iter().all(|v| v.is_finite()) {
                let after = cost(&next);
                if after <= now {
                    x = next;
                    now = after;
                    moved = true;
                    break;
                }
            }
            scale *= 0.5;
        }
        if !moved || step.iter().map(|s| s.abs()).fold(0.0, f64::max) * scale < 1e-9 {
            break;
        }
    }
    Some(x)
}

/// Wires hanging in a zone: clusters of points more than `above` over the
/// ground that run long and thin in plan (poles' columns set aside), parted
/// where they lie apart across, each fitted with a catenary carried to the
/// poles at its ends; with span, sag from the chord, and its lowest height
/// above the ground.
#[allow(clippy::too_many_arguments)]
pub fn wires(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], above: f64, ground: Option<&Grid>, ground_label: &str, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let (ring, lo, hi) = zone(polygon)?;
    if !(0.0..=200.0).contains(&above) {
        return Err("Wires are looked for from 0 to 200 m above the ground.".into());
    }
    let ground = zone_ground(cloud, lo, hi, ground, ground_label)?;
    let (voxels, counts) = standing(cloud, name, &ring, lo, hi, &ground, above, progress)?;
    // Candidates: clusters whose voxels, poles' columns aside, run long and thin.
    let mut owner: HashMap<(i64, i64, i64), (usize, bool)> = HashMap::new();
    let mut candidates = 0usize;
    for members in clusters(&voxels) {
        let mut columns: HashMap<(i64, i64), usize> = HashMap::new();
        for k in &members {
            *columns.entry((k.0, k.1)).or_default() += 1;
        }
        let is_pole = |k: &(i64, i64, i64)| columns.get(&(k.0, k.1)).copied().unwrap_or(0) >= 3;
        let middles: Vec<[f64; 3]> = members.iter().filter(|k| !is_pole(k)).filter_map(|k| voxels.get(k)).map(|v| [0, 1, 2].map(|a| (v.lo[a] + v.hi[a]) * 0.5)).collect();
        let Some((d, m, along, across)) = plan_axis(&middles) else {
            continue;
        };
        let reach = middles.iter().map(|p| (p[0] - m[0]) * d[0] + (p[1] - m[1]) * d[1]).fold((f64::MAX, f64::MIN), |(a, b), s| (a.min(s), b.max(s)));
        if along < WIRE_RATIO * across.max(0.05) || reach.1 - reach.0 < LEAST_WIRE {
            continue;
        }
        for k in &members {
            owner.insert(*k, (candidates, is_pole(k)));
        }
        candidates += 1;
    }
    // Their points, gathered again: the wire's, and the poles' beside it.
    let mut wire_points: Vec<Vec<[f64; 3]>> = vec![Vec::new(); candidates];
    let mut pole_points: Vec<Vec<[f64; 3]>> = vec![Vec::new(); candidates];
    let mut gathered = 0usize;
    if candidates > 0 {
        cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
            for (i, p) in c.world.iter().enumerate() {
                if is_noise(c.class.get(i).copied()) || !inside(p[0], p[1], &ring) || gathered >= MOST_WIRE_POINTS {
                    continue;
                }
                if !ground.at(p[0], p[1]).is_some_and(|z| p[2] - z > above) {
                    continue;
                }
                let key = ((p[0] / VOXEL).floor() as i64, (p[1] / VOXEL).floor() as i64, (p[2] / VOXEL).floor() as i64);
                if let Some((g, pole)) = owner.get(&key) {
                    let list = if *pole { pole_points.get_mut(*g) } else { wire_points.get_mut(*g) };
                    if let Some(list) = list {
                        list.push(*p);
                        gathered += 1;
                    }
                }
            }
            true
        });
    }
    let mut shapes = Vec::new();
    let mut rows = Vec::new();
    for (points, poles) in wire_points.iter().zip(&pole_points) {
        let Some((d, m, _, _)) = plan_axis(points) else {
            continue;
        };
        // Parted where the points lie apart across the line.
        let n = [-d[1], d[0]];
        let mut order: Vec<(f64, [f64; 3])> = points.iter().map(|p| ((p[0] - m[0]) * n[0] + (p[1] - m[1]) * n[1], *p)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut parts: Vec<Vec<[f64; 3]>> = vec![Vec::new()];
        for (k, (t, p)) in order.iter().enumerate() {
            if k > 0 && order.get(k - 1).is_some_and(|(before, _)| t - before > WIRE_GAP) {
                parts.push(Vec::new());
            }
            if let Some(part) = parts.last_mut() {
                part.push(*p);
            }
        }
        for part in parts.iter().filter(|p| p.len() >= 10) {
            let Some((d, m, _, _)) = plan_axis(part) else {
                continue;
            };
            let zm = part.iter().map(|p| p[2]).sum::<f64>() / part.len() as f64;
            let sz: Vec<[f64; 2]> = part.iter().map(|p| [(p[0] - m[0]) * d[0] + (p[1] - m[1]) * d[1], p[2] - zm]).collect();
            let (mut s0, mut s1) = sz.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[0]), b.max(p[0])));
            if s1 - s0 < LEAST_WIRE {
                continue;
            }
            // Carried to the poles at its ends: their bodies, well below the wire.
            let mut ends = (Vec::new(), Vec::new());
            for p in poles {
                let (s, t) = ((p[0] - m[0]) * d[0] + (p[1] - m[1]) * d[1], (p[0] - m[0]) * -d[1] + (p[1] - m[1]) * d[0]);
                if t.abs() <= 1.0 && p[2] - zm < -1.0 {
                    if (s0 - 2.0..=s0 + 0.5).contains(&s) {
                        ends.0.push([p[0], p[1]]);
                    } else if (s1 - 0.5..=s1 + 2.0).contains(&s) {
                        ends.1.push([p[0], p[1]]);
                    }
                }
            }
            let centre = |list: &Vec<[f64; 2]>| (!list.is_empty()).then(|| list.iter().fold([0.0; 2], |a, p| [a[0] + p[0] / list.len() as f64, a[1] + p[1] / list.len() as f64]));
            if let Some(c) = centre(&ends.0) {
                s0 = s0.min((c[0] - m[0]) * d[0] + (c[1] - m[1]) * d[1]);
            }
            if let Some(c) = centre(&ends.1) {
                s1 = s1.max((c[0] - m[0]) * d[0] + (c[1] - m[1]) * d[1]);
            }
            let fit = catenary(&sz);
            let height = |s: f64| -> f64 {
                match fit {
                    Some([z0, at, k]) => zm + z0 + k * ((((s - at) / k).clamp(-50.0, 50.0)).cosh() - 1.0),
                    None => zm,
                }
            };
            let rms = (sz.iter().map(|p| (height(p[0]) - zm - p[1]).powi(2)).sum::<f64>() / sz.len() as f64).sqrt();
            let span = s1 - s0;
            let samples = ((span / 1.0).ceil() as usize).clamp(10, 500);
            let (z_start, z_end) = (height(s0), height(s1));
            let (mut sag, mut clearance) = (0.0f64, f64::INFINITY);
            let mut line = Vec::with_capacity(samples + 1);
            for i in 0..=samples {
                let s = s0 + span * i as f64 / samples as f64;
                let z = height(s);
                let (x, y) = (m[0] + d[0] * s, m[1] + d[1] * s);
                sag = sag.max(z_start + (z_end - z_start) * (s - s0) / span - z);
                if let Some(g) = ground.at(x, y) {
                    clearance = clearance.min(z - g);
                }
                line.push([x, y, z]);
            }
            let k = fit.map_or(f64::INFINITY, |f| f[2]);
            rows.push(vec![format!("{}", shapes.len() + 1), format!("{span:.2}"), format!("{sag:.3}"), if clearance.is_finite() { format!("{clearance:.2}") } else { String::new() }, if k.is_finite() { format!("{k:.1}") } else { "straight".into() }, part.len().to_string(), format!("{rms:.3}")]);
            let mut values = vec![("sag".to_string(), sag), ("span".to_string(), span)];
            if clearance.is_finite() {
                values.push(("clearance".to_string(), clearance));
            }
            if k.is_finite() {
                values.push(("catenary".to_string(), k));
            }
            shapes.push(FoundShape { kind: "wire".into(), points: line, closed: false, values });
            if shapes.len() >= MOST_BOXES {
                break;
            }
        }
    }
    let most_sag = shapes.iter().filter_map(|w| w.values.iter().find(|(k, _)| k == "sag").map(|(_, v)| *v)).fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))));
    let lowest = shapes.iter().filter_map(|w| w.values.iter().find(|(k, _)| k == "clearance").map(|(_, v)| *v)).fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.min(v))));
    let message = match (shapes.len(), most_sag) {
        (0, _) | (_, None) => format!("{name}: no wire found more than {above} m above {}.", ground.words()),
        (1, Some(sag)) => format!("{name}: 1 wire, its sag {sag:.2} m{}.", lowest.map_or(String::new(), |l| format!(", {l:.2} m above {} at its lowest", ground.words()))),
        (n, Some(sag)) => format!("{name}: {n} wires, the largest sag {sag:.2} m{}.", lowest.map_or(String::new(), |l| format!(", the lowest {l:.2} m above {}", ground.words()))),
    };
    let mut message = message;
    if counts.unground > 0 {
        message.push_str(&format!(" {} points in the zone had no ground under them and were not measured.", counts.unground));
    }
    let table = Table { title: "Wires".into(), columns: ["Wire", "Span (m)", "Sag (m)", "Lowest above ground (m)", "Catenary (m)", "Points", "Fit RMS (m)"].map(String::from).to_vec(), rows };
    Ok(Outcome { message, tables: vec![table], shapes, ..Outcome::default() })
}

/// Planes are grown over 10 cm voxel middles. A middle's normal is fitted to
/// its neighbours within 30 cm; a region takes the middles beside it whose
/// normals lie within 10° of its seed's and that lie within 5 cm of its plane.
const PLANE_VOXEL: f64 = 0.1;
const PLANE_REACH: f64 = 0.3;
const PLANE_ANGLE: f64 = 10.0;
const PLANE_DISTANCE: f64 = 0.05;
const MOST_PLANE_VOXELS: usize = 3_000_000;

/// The corners round points in a plane (Andrew's monotone chain), anticlockwise.
fn hull(mut points: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let turn = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(points.len() + 1);
    for pass in 0..2 {
        let start = out.len();
        let list: Box<dyn Iterator<Item = &[f64; 2]>> = if pass == 0 { Box::new(points.iter()) } else { Box::new(points.iter().rev()) };
        for p in list {
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], *p) <= 0.0 {
                out.pop();
            }
            out.push(*p);
        }
        out.pop();
    }
    out
}

/// Planes in building points inside a zone (walls, floors, roofs): regions of
/// like normals of at least `least` points, each outlined round its points on
/// its plane and labelled by how it lies: a wall within 10° of upright; a
/// floor or roof within 10° of level (a roof when no level plane lies over
/// it); else a sloping roof.
pub fn planes(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], least: usize, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    use super::Near;
    use glam::DVec3;
    let (ring, lo, hi) = zone(polygon)?;
    let least = least.clamp(10, 10_000_000) as u64;
    // Voxel middles, from a local origin so far-off coordinates keep their precision.
    let mut cells: HashMap<(i64, i64, i64), ([f64; 3], u32)> = HashMap::new();
    let mut base_z: Option<f64> = None;
    let mut too_many = false;
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(p[0], p[1], &ring) {
                continue;
            }
            let bz = *base_z.get_or_insert(p[2]);
            let local = [p[0] - lo[0], p[1] - lo[1], p[2] - bz];
            let key = ((local[0] / PLANE_VOXEL).floor() as i64, (local[1] / PLANE_VOXEL).floor() as i64, (local[2] / PLANE_VOXEL).floor() as i64);
            if cells.len() >= MOST_PLANE_VOXELS && !cells.contains_key(&key) {
                too_many = true;
                return false;
            }
            let cell = cells.entry(key).or_insert(([0.0; 3], 0));
            for k in 0..3 {
                cell.0[k] += local[k];
            }
            cell.1 += 1;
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
        return Err(format!("{name} holds more than {MOST_PLANE_VOXELS} ten-centimetre voxels of points: draw a smaller zone round one building."));
    }
    if cells.is_empty() {
        return Err(format!("No point of the cloud lies in {name}."));
    }
    let base = [lo[0], lo[1], base_z.unwrap_or(0.0)];
    let mut keys: Vec<(i64, i64, i64)> = cells.keys().copied().collect();
    keys.sort_unstable();
    let (middles, weights): (Vec<DVec3>, Vec<u32>) = keys.iter().filter_map(|k| cells.get(k)).map(|(s, n)| (DVec3::new(s[0], s[1], s[2]) / f64::from(*n), *n)).unzip();
    let near = Near::build(&middles, PLANE_REACH);
    // Each middle's normal, and how flat its neighbourhood lies.
    let mut normals: Vec<Option<(DVec3, f64)>> = vec![None; middles.len()];
    for (i, m) in middles.iter().enumerate() {
        let around = near.within(*m, PLANE_REACH);
        if around.len() < 6 {
            continue;
        }
        let k = around.len() as f64;
        let mean = around.iter().filter_map(|j| middles.get(*j)).fold(DVec3::ZERO, |a, p| a + *p) / k;
        let mut cov = [[0.0f64; 3]; 3];
        for p in around.iter().filter_map(|j| middles.get(*j)) {
            let d = (*p - mean).to_array();
            for a in 0..3 {
                for b in 0..3 {
                    cov[a][b] += d[a] * d[b] / k;
                }
            }
        }
        let [_, middle, least_value] = eigen_sym3(cov);
        if !(middle > 0.0) || least_value > 0.05 * middle {
            continue;
        }
        if let (Some(n), Some(slot)) = (least_axis(cov, least_value), normals.get_mut(i)) {
            *slot = Some((DVec3::from_array(n), least_value / middle));
        }
    }
    // Regions, grown from the flattest seeds.
    let mut order: Vec<usize> = (0..middles.len()).filter(|i| normals.get(*i).is_some_and(|n| n.is_some())).collect();
    order.sort_by(|a, b| {
        let flat = |i: &usize| normals.get(*i).copied().flatten().map_or(f64::MAX, |n| n.1);
        flat(a).total_cmp(&flat(b))
    });
    let cos_angle = PLANE_ANGLE.to_radians().cos();
    let mut taken = vec![false; middles.len()];
    let mut regions: Vec<Vec<usize>> = Vec::new();
    let mut small = 0usize;
    for seed in order {
        if taken.get(seed).copied().unwrap_or(true) {
            continue;
        }
        let (Some(Some((n0, _))), Some(p0)) = (normals.get(seed).copied(), middles.get(seed).copied()) else {
            continue;
        };
        if let Some(t) = taken.get_mut(seed) {
            *t = true;
        }
        let (mut stack, mut members) = (vec![seed], Vec::new());
        while let Some(i) = stack.pop() {
            members.push(i);
            let Some(here) = middles.get(i).copied() else {
                continue;
            };
            for j in near.within(here, PLANE_REACH) {
                let joins = !taken.get(j).copied().unwrap_or(true)
                    && normals.get(j).copied().flatten().is_some_and(|(nj, _)| nj.dot(n0).abs() >= cos_angle)
                    && middles.get(j).is_some_and(|m| (*m - p0).dot(n0).abs() <= PLANE_DISTANCE);
                if joins {
                    if let Some(t) = taken.get_mut(j) {
                        *t = true;
                    }
                    stack.push(j);
                }
            }
        }
        let weight: u64 = members.iter().filter_map(|i| weights.get(*i)).map(|w| u64::from(*w)).sum();
        if weight >= least {
            regions.push(members);
        } else {
            small += 1;
        }
    }
    // Edges: middles near a plane's edge have normals mixed with the next
    // plane's, so growth stops short of them. Each plane takes the untaken
    // middles beside it that lie on it, whatever their normals.
    for members in regions.iter_mut() {
        let pts: Vec<DVec3> = members.iter().filter_map(|i| middles.get(*i).copied()).collect();
        let k = pts.len() as f64;
        let mean = pts.iter().fold(DVec3::ZERO, |a, p| a + *p) / k;
        let mut cov = [[0.0f64; 3]; 3];
        for p in &pts {
            let d = (*p - mean).to_array();
            for a in 0..3 {
                for b in 0..3 {
                    cov[a][b] += d[a] * d[b] / k;
                }
            }
        }
        let [_, _, least_value] = eigen_sym3(cov);
        let Some(n) = least_axis(cov, least_value).map(DVec3::from_array) else {
            continue;
        };
        let mut added = Vec::new();
        for i in members.iter() {
            let Some(here) = middles.get(*i).copied() else {
                continue;
            };
            for j in near.within(here, PLANE_REACH) {
                if !taken.get(j).copied().unwrap_or(true) && middles.get(j).is_some_and(|m| (*m - mean).dot(n).abs() <= PLANE_DISTANCE) {
                    if let Some(t) = taken.get_mut(j) {
                        *t = true;
                    }
                    added.push(j);
                }
            }
        }
        members.extend(added);
    }
    // Each region: its plane, its outline on it, and how it lies.
    struct Found {
        kind: &'static str,
        outline: Vec<[f64; 3]>,
        area: f64,
        tilt: f64,
        mean_z: f64,
        lo: [f64; 2],
        hi: [f64; 2],
        points: u64,
    }
    let mut found: Vec<Found> = Vec::new();
    for members in &regions {
        let pts: Vec<DVec3> = members.iter().filter_map(|i| middles.get(*i).copied()).collect();
        let k = pts.len() as f64;
        let mean = pts.iter().fold(DVec3::ZERO, |a, p| a + *p) / k;
        let mut cov = [[0.0f64; 3]; 3];
        for p in &pts {
            let d = (*p - mean).to_array();
            for a in 0..3 {
                for b in 0..3 {
                    cov[a][b] += d[a] * d[b] / k;
                }
            }
        }
        let [_, _, least_value] = eigen_sym3(cov);
        let Some(n) = least_axis(cov, least_value).map(DVec3::from_array) else {
            continue;
        };
        let n = if n.z < 0.0 { -n } else { n };
        let u = if n.z.abs() < 0.9 { DVec3::Z.cross(n).normalize_or_zero() } else { DVec3::X.reject_from(n).normalize_or_zero() };
        let v = n.cross(u);
        let corners = hull(pts.iter().map(|p| [(*p - mean).dot(u), (*p - mean).dot(v)]).collect());
        if corners.len() < 3 {
            continue;
        }
        let area = 0.5 * corners.iter().zip(corners.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs();
        let outline: Vec<[f64; 3]> = corners.iter().map(|c| (mean + u * c[0] + v * c[1]).to_array()).map(|p| [p[0] + base[0], p[1] + base[1], p[2] + base[2]]).collect();
        let tilt = n.z.abs().clamp(0.0, 1.0).acos().to_degrees();
        let kind = if tilt <= PLANE_ANGLE {
            "level"
        } else if tilt >= 90.0 - PLANE_ANGLE {
            "wall"
        } else {
            "roof"
        };
        let (mut plo, mut phi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &outline {
            for a in 0..2 {
                plo[a] = plo[a].min(p[a]);
                phi[a] = phi[a].max(p[a]);
            }
        }
        let points: u64 = members.iter().filter_map(|i| weights.get(*i)).map(|w| u64::from(*w)).sum();
        found.push(Found { kind, outline, area, tilt, mean_z: mean.z + base[2], lo: plo, hi: phi, points });
    }
    // A level plane is a roof when no other level plane lies over it.
    let levels: Vec<(f64, [f64; 2], [f64; 2])> = found.iter().filter(|f| f.kind == "level").map(|f| (f.mean_z, f.lo, f.hi)).collect();
    let mut shapes = Vec::new();
    let mut rows = Vec::new();
    for f in &found {
        let kind = if f.kind == "level" {
            let covered = levels.iter().any(|(z, lo, hi)| *z > f.mean_z + 0.5 && lo[0] < f.hi[0] && hi[0] > f.lo[0] && lo[1] < f.hi[1] && hi[1] > f.lo[1]);
            if covered {
                "floor"
            } else {
                "roof"
            }
        } else {
            f.kind
        };
        rows.push(vec![format!("{}", shapes.len() + 1), kind.to_string(), format!("{:.2}", f.area), format!("{:.1}", f.tilt), format!("{:.2}", f.mean_z), f.points.to_string()]);
        shapes.push(FoundShape { kind: kind.into(), points: f.outline.clone(), closed: true, values: vec![("area".into(), f.area), ("tilt".into(), f.tilt)] });
        if shapes.len() >= MOST_BOXES {
            break;
        }
    }
    let count = |k: &str| shapes.iter().filter(|s| s.kind == k).count();
    let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut message = format!("{name}: {}, {}, {}", plural(count("wall"), "wall", "walls"), plural(count("floor"), "floor", "floors"), plural(count("roof"), "roof", "roofs"));
    message.push_str(&format!(" from {} points.", weights.iter().map(|w| u64::from(*w)).sum::<u64>()));
    if small > 0 {
        message.push_str(&format!(" {small} patches under {least} points left out."));
    }
    if found.len() > MOST_BOXES {
        message.push_str(&format!(" {} planes found: the first {MOST_BOXES} are drawn.", found.len()));
    }
    let table = Table { title: "Planes".into(), columns: ["Plane", "Kind", "Area (m²)", "Tilt (°)", "Height (m)", "Points"].map(String::from).to_vec(), rows };
    Ok(Outcome { message, tables: vec![table], shapes, ..Outcome::default() })
}
