//! A road from a surface grid along its line: at each station the fall
//! either side of the line and the deepest rut under a 1.8 m straightedge,
//! and along the line its height and how rough it rides.

use super::chart::Chart;
use super::Grid;

/// The straightedge laid across a wheel path, the step along the line
/// roughness is read at, and the most stations a run makes.
const STRAIGHTEDGE: f64 = 1.8;
const ALONG_STEP: f64 = 0.25;
const MOST_STATIONS: usize = 2000;
/// Ruts are read from cells this fine or finer; the most steps along a line, and its most corners.
const RUT_CELL: f64 = 0.1;
const MOST_ALONG: f64 = 200_000.0;
const MOST_CORNERS: usize = 10_000;

/// One station across the road.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Station {
    /// Distance along the line, in plan.
    pub at: f64,
    /// How far each side falls away from the line, in percent (negative: it rises outward).
    pub fall_left: Option<f64>,
    pub fall_right: Option<f64>,
    /// The deepest gap under a 1.8 m straightedge each side, in metres.
    pub rut_left: Option<f64>,
    pub rut_right: Option<f64>,
}

/// A road's stations, its deepest rut (where, how deep), its roughness
/// (the RMS change in slope between 0.25 m steps along the line, in mm a
/// metre) and its height along the line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pavement {
    pub stations: Vec<Station>,
    pub deepest: Option<(f64, f64)>,
    pub roughness: Option<f64>,
    pub profile: Chart,
    /// What could not be read, and why (ruts on coarse cells).
    pub note: String,
    /// The step along the line its height and roughness were read at.
    pub along: f64,
}

/// Plan distances along a line to its corners.
fn stations_of(line: &[[f64; 3]]) -> Vec<f64> {
    let mut at = vec![0.0];
    for w in line.windows(2) {
        at.push(at.last().copied().unwrap_or(0.0) + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    at
}

/// The place on a line `s` along it in plan, and its direction there.
fn place(line: &[[f64; 3]], at: &[f64], s: f64) -> Option<([f64; 2], [f64; 2])> {
    let seg = at.windows(2).position(|w| s <= w[1]).unwrap_or(at.len().saturating_sub(2));
    let (a, b, s0, s1) = (line.get(seg)?, line.get(seg + 1)?, *at.get(seg)?, *at.get(seg + 1)?);
    let len = s1 - s0;
    if !(len > 0.0) {
        return None;
    }
    let t = ((s - s0) / len).clamp(0.0, 1.0);
    Some(([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], [(b[0] - a[0]) / len, (b[1] - a[1]) / len]))
}

/// The slope (dz per metre of offset) of the line that best fits points.
fn slope_of(points: &[[f64; 2]]) -> Option<f64> {
    if points.len() < 3 {
        return None;
    }
    let n = points.len() as f64;
    let (mo, mz) = points.iter().fold((0.0, 0.0), |(o, z), p| (o + p[0] / n, z + p[1] / n));
    let (mut soo, mut soz) = (0.0, 0.0);
    for p in points {
        soo += (p[0] - mo).powi(2);
        soz += (p[0] - mo) * (p[1] - mz);
    }
    (soo > 1e-12).then(|| soz / soo)
}

/// The deepest gap under a straightedge laid across a run of points (offset,
/// height), sliding along it: the straightedge rests on the highest points
/// under it, the upper hull of each window.
fn rut(points: &[[f64; 2]]) -> Option<f64> {
    if points.len() < 3 {
        return None;
    }
    let mut deepest = 0.0f64;
    let mut end = 0;
    for start in 0..points.len() {
        let from = points.get(start)?[0];
        while end + 1 < points.len() && points.get(end + 1).is_some_and(|p| p[0] - from <= STRAIGHTEDGE) {
            end += 1;
        }
        let window = points.get(start..=end.max(start))?;
        // The upper hull, left to right.
        let mut hull: Vec<[f64; 2]> = Vec::with_capacity(window.len());
        for p in window {
            while hull.len() >= 2 {
                let (a, b) = (hull[hull.len() - 2], hull[hull.len() - 1]);
                if (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) >= 0.0 {
                    hull.pop();
                } else {
                    break;
                }
            }
            hull.push(*p);
        }
        let mut k = 0;
        for p in window {
            while k + 1 < hull.len() && hull[k + 1][0] < p[0] {
                k += 1;
            }
            if let (Some(a), Some(b)) = (hull.get(k), hull.get(k + 1)) {
                let t = if b[0] > a[0] { (p[0] - a[0]) / (b[0] - a[0]) } else { 0.0 };
                deepest = deepest.max(a[1] + (b[1] - a[1]) * t - p[1]);
            }
        }
        if end + 1 >= points.len() {
            break;
        }
    }
    Some(deepest)
}

/// A road along a line on a surface grid: stations every `every` metres
/// (and at the end), each read across `width` metres centred on the line.
pub fn pavement(grid: &Grid, line: &[[f64; 3]], every: f64, width: f64) -> Result<Pavement, String> {
    if line.len() > MOST_CORNERS {
        return Err(format!("The road's line has {} corners: at most {MOST_CORNERS}. Simplify it, or split it.", line.len()));
    }
    let line: Vec<[f64; 3]> = line.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if line.len() < 2 {
        return Err("A road needs a line of two points or more.".into());
    }
    if !(0.1..=1000.0).contains(&every) {
        return Err("Stations are from 0.1 m to 1000 m apart.".into());
    }
    if !(0.5..=100.0).contains(&width) {
        return Err("A road is read across 0.5 m to 100 m.".into());
    }
    let at = stations_of(&line);
    let length = at.last().copied().unwrap_or(0.0);
    if !(length > 0.0 && length.is_finite()) {
        return Err("The line has no length.".into());
    }
    let full = (length / every).floor();
    let count = full + 1.0 + if length - full * every > 1e-9 { 1.0 } else { 0.0 };
    if !(count <= MOST_STATIONS as f64) {
        return Err(format!("Stations every {every} m along {length:.1} m would make {count:.0} of them: at most {MOST_STATIONS}."));
    }
    let step = (grid.cell * 0.5).max(0.01);
    let half = width * 0.5;
    let across = (width / step).floor() as usize;
    let mut out = Pavement::default();
    for k in 0..count as usize {
        let s = (k as f64 * every).min(length);
        let Some((p, d)) = place(&line, &at, s) else {
            continue;
        };
        // Right of the line, looking along it.
        let n = [d[1], -d[0]];
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for i in 0..=across {
            let o = -half + i as f64 * step;
            if let Some(z) = grid.sample(p[0] + n[0] * o, p[1] + n[1] * o) {
                let z = f64::from(z);
                if o <= 0.0 {
                    left.push([o, z]);
                }
                if o >= 0.0 {
                    right.push([o, z]);
                }
            }
        }
        let fine = grid.cell <= RUT_CELL + 1e-9;
        let station = Station { at: s, fall_left: slope_of(&left).map(|b| b * 100.0), fall_right: slope_of(&right).map(|b| -b * 100.0), rut_left: rut(&left).filter(|_| fine), rut_right: rut(&right).filter(|_| fine) };
        for depth in [station.rut_left, station.rut_right].into_iter().flatten() {
            if out.deepest.is_none_or(|(_, d)| depth > d) {
                out.deepest = Some((s, depth));
            }
        }
        out.stations.push(station);
    }
    if out.stations.iter().all(|s| s.fall_left.is_none() && s.fall_right.is_none()) {
        return Err("The road's line does not cross the grid's known cells.".into());
    }
    if grid.cell > RUT_CELL + 1e-9 {
        out.note = format!("ruts need a surface of 10 cm cells or finer (this one has {} m cells)", grid.cell);
    }
    // Along the line: its height every quarter metre (or every cell, if
    // coarser, and never more than 200,000 steps), and how its slope changes.
    let along = ALONG_STEP.max(grid.cell).max(length / MOST_ALONG);
    out.along = along;
    let steps = (length / along).floor() as usize;
    let mut seg = 0usize;
    let mut heights: Vec<Option<f64>> = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let s = (i as f64 * along).min(length);
        while seg + 2 < at.len() && at.get(seg + 1).is_some_and(|x| *x < s) {
            seg += 1;
        }
        let here = match (line.get(seg), line.get(seg + 1), at.get(seg), at.get(seg + 1)) {
            (Some(a), Some(b), Some(s0), Some(s1)) if s1 > s0 => {
                let t = ((s - s0) / (s1 - s0)).clamp(0.0, 1.0);
                grid.sample(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t).map(f64::from)
            }
            _ => None,
        };
        heights.push(here);
    }
    let changes: Vec<f64> = heights.windows(3).filter_map(|w| Some((w[2]? - 2.0 * w[1]? + w[0]?) / along)).collect();
    if !changes.is_empty() {
        out.roughness = Some(1000.0 * (changes.iter().map(|c| c * c).sum::<f64>() / changes.len() as f64).sqrt());
    }
    let keep = heights.len().div_ceil(super::chart::MOST_POINTS).max(1);
    let mut profile = Chart { title: "Height along the road".into(), x: "Along".into(), y: "Height".into(), ..Chart::default() };
    let mut open = false;
    for (i, h) in heights.iter().enumerate().step_by(keep) {
        match h {
            Some(z) => {
                if !open && !profile.line.is_empty() {
                    profile.breaks.push(profile.line.len());
                }
                profile.line.push([(i as f64 * along).min(length), *z]);
                open = true;
            }
            None => open = false,
        }
    }
    out.profile = profile;
    Ok(out)
}
