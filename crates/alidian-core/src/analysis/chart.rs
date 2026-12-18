//! Charts kept with results — a line with gaps where nothing is known, and
//! dots — and the profiles made from grids and clouds.

use super::{Cloud, Grid, Outcome};
use serde::{Deserialize, Serialize};

/// The most points a chart's line, or its dots, may hold.
pub const MOST_POINTS: usize = 5_000;

/// A chart: `line` drawn as a line (broken before each index in
/// `breaks`), `dots` drawn as dots; x and y name the axes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub title: String,
    pub x: String,
    pub y: String,
    pub line: Vec<[f64; 2]>,
    pub breaks: Vec<usize>,
    pub dots: Vec<[f64; 2]>,
}

impl Chart {
    /// Keep a chart read from a file or a worker within bounds and finite.
    pub fn tidy(mut self) -> Chart {
        let ok = |p: &[f64; 2]| p.iter().all(|v| v.is_finite());
        self.line.retain(ok);
        self.line.truncate(MOST_POINTS);
        self.dots.retain(ok);
        self.dots.truncate(MOST_POINTS);
        let n = self.line.len();
        self.breaks.retain(|b| *b > 0 && *b < n);
        self.title = self.title.chars().take(200).collect();
        self
    }
}

/// The plan length of a polyline and the distance along it to each corner.
fn stations(line: &[[f64; 3]]) -> Vec<f64> {
    let mut at = vec![0.0];
    for w in line.windows(2) {
        let d = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        at.push(at.last().copied().unwrap_or(0.0) + d);
    }
    at
}

/// A grid's height along a line, sampled every `step` (at most 5,000 samples).
pub fn profile(grid: &Grid, line: &[[f64; 3]], step: f64) -> Result<Chart, String> {
    let line: Vec<[f64; 3]> = line.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if line.len() < 2 {
        return Err("A profile needs a line of two points or more.".into());
    }
    let at = stations(&line);
    let length = at.last().copied().unwrap_or(0.0);
    if !(length > 0.0) {
        return Err("The line has no length.".into());
    }
    let step = if step.is_finite() && step > 0.0 { step } else { grid.cell * 0.5 };
    let step = step.max(grid.cell * 0.1).max(length / (MOST_POINTS - 1) as f64);
    let samples = (length / step).floor() as usize;
    let mut chart = Chart { title: String::new(), x: "Along".into(), y: "Height".into(), ..Chart::default() };
    let mut seg = 0;
    let mut open = false;
    for k in 0..=samples + 1 {
        let d = (k as f64 * step).min(length);
        if k == samples + 1 && (d - chart.line.last().map_or(-1.0, |p| p[0])).abs() < 1e-9 {
            break;
        }
        while seg + 2 < at.len() && at.get(seg + 1).is_some_and(|s| *s < d) {
            seg += 1;
        }
        let (Some(a), Some(b), Some(s0), Some(s1)) = (line.get(seg), line.get(seg + 1), at.get(seg), at.get(seg + 1)) else {
            break;
        };
        let t = if s1 - s0 > 0.0 { ((d - s0) / (s1 - s0)).clamp(0.0, 1.0) } else { 0.0 };
        let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
        match grid.sample(x, y) {
            Some(z) => {
                if !open && !chart.line.is_empty() {
                    chart.breaks.push(chart.line.len());
                }
                chart.line.push([d, f64::from(z)]);
                open = true;
            }
            None => open = false,
        }
    }
    if chart.line.is_empty() {
        return Err("The line does not cross the grid's known cells.".into());
    }
    Ok(chart)
}

/// The most sections one run may make.
pub const MOST_SECTIONS: usize = 200;
/// The most charts a result keeps (made, or read from a file).
pub const MOST_CHARTS: usize = MOST_SECTIONS;

/// Sections across a line every `every` metres (and at its end), each
/// `width` wide and centred on the line, as charts of offset against height.
pub fn sections(grid: &Grid, line: &[[f64; 3]], every: f64, width: f64, step: f64) -> Result<Vec<(f64, Chart)>, String> {
    let line: Vec<[f64; 3]> = line.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if line.len() < 2 {
        return Err("Sections need a line of two points or more.".into());
    }
    if !(width.is_finite() && width > 0.0) {
        return Err("A section needs a width above zero.".into());
    }
    if !(every.is_finite() && every > 0.0) {
        return Err("The sections need a distance between them above zero.".into());
    }
    let at = stations(&line);
    let length = at.last().copied().unwrap_or(0.0);
    // One every `every` from the start and one at the end, counted in f64 so
    // a long line cannot wrap the count.
    let full = (length / every).floor();
    let count = full + 1.0 + if length - full * every > 1e-9 { 1.0 } else { 0.0 };
    if !(count <= MOST_SECTIONS as f64) {
        return Err(format!("Sections every {every} m along {length:.1} m would make {count:.0} of them: at most {MOST_SECTIONS}; use a longer distance between them."));
    }
    let mut out = Vec::new();
    let mut seg = 0;
    for k in 0..count as usize {
        let s = (k as f64 * every).min(length);
        while seg + 2 < at.len() && at.get(seg + 1).is_some_and(|x| *x < s) {
            seg += 1;
        }
        let (Some(a), Some(b), Some(s0), Some(s1)) = (line.get(seg), line.get(seg + 1), at.get(seg), at.get(seg + 1)) else {
            break;
        };
        let len = s1 - s0;
        if len > 0.0 {
            let t = ((s - s0) / len).clamp(0.0, 1.0);
            let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            // Across the line, from its left to its right looking along it
            // (offsets to the right positive, as sections are read).
            let (nx, ny) = ((b[1] - a[1]) / len, -(b[0] - a[0]) / len);
            let half = width * 0.5;
            let across = [[p[0] - nx * half, p[1] - ny * half, 0.0], [p[0] + nx * half, p[1] + ny * half, 0.0]];
            if let Ok(mut chart) = profile(grid, &across, step) {
                for q in &mut chart.line {
                    q[0] -= half;
                }
                chart.title = format!("Section at {s:.2} m");
                chart.x = "Offset, right +".into();
                out.push((s, chart));
            }
        }
    }
    if out.is_empty() {
        return Err("No section crosses the grid's known cells.".into());
    }
    Ok(out)
}

/// The cloud's points within half `width` of a line (beside a segment, not
/// past its ends), as distance along against height: at most 5,000, kept
/// evenly by a fixed-seed reservoir.
pub fn near_line(cloud: &dyn Cloud, line: &[[f64; 3]], width: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let line: Vec<[f64; 3]> = line.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().take(10_000).collect();
    if line.len() < 2 {
        return Err("A profile needs a line of two points or more.".into());
    }
    let half = if width.is_finite() && width > 0.0 { (width * 0.5).min(500.0) } else { 0.5 };
    let at = stations(&line);
    // Every height; the plan box round the line widened by half the width.
    let (mut lo, mut hi) = ([f64::MAX, f64::MAX, f64::MIN], [f64::MIN, f64::MIN, f64::MAX]);
    for p in &line {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k] - half);
            hi[k] = hi[k].max(p[k] + half);
        }
    }
    let total = cloud.count().max(1);
    let (mut seen, mut found) = (0u64, 0u64);
    let mut kept: Vec<[f64; 2]> = Vec::new();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    cloud.each_in(lo, hi, &mut |c| {
        for w in &c.world {
            let mut best: Option<(f64, f64)> = None;
            for (k, s) in line.windows(2).enumerate() {
                let (dx, dy) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                let len2 = dx * dx + dy * dy;
                if len2 <= 0.0 {
                    continue;
                }
                let t = ((w[0] - s[0][0]) * dx + (w[1] - s[0][1]) * dy) / len2;
                if !(0.0..=1.0).contains(&t) {
                    continue;
                }
                let off = ((w[0] - s[0][0]) * dy - (w[1] - s[0][1]) * dx).abs() / len2.sqrt();
                if off <= half && best.is_none_or(|(o, _)| off < o) {
                    best = Some((off, at.get(k).copied().unwrap_or(0.0) + t * len2.sqrt()));
                }
            }
            if let Some((_, along)) = best {
                found += 1;
                let dot = [along, w[2]];
                if kept.len() < MOST_POINTS {
                    kept.push(dot);
                } else {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let j = (seed >> 11) % found;
                    if let Some(slot) = kept.get_mut(j as usize) {
                        *slot = dot;
                    }
                }
            }
        }
        seen += c.world.len() as u64;
        progress((seen as f32 / total as f32).min(1.0));
        true
    });
    kept.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let message = format!("{found} points lie within {half} m of the line{}.", if found as usize > MOST_POINTS { format!("; {MOST_POINTS} of them are shown") } else { String::new() });
    Ok(Outcome { message, charts: vec![Chart { dots: kept, ..Chart::default() }], ..Outcome::default() })
}
