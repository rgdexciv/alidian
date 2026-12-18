//! Classification. The ground comes from a progressive morphological filter
//! over a grid of the lowest point in each cell: openings with windows that
//! grow, each taking away what stands higher above the opened surface than
//! the slope allows. Every other point is then classed by its height above
//! that ground (low, medium or high vegetation), or as a building where it
//! stands more than 2 m up on a flat patch of points (a roof, a wall).

use super::{gather, Cloud, Grid, Near, Outcome};
use glam::DVec3;
use std::collections::VecDeque;
use std::f64::consts::PI;

/// Heights above the ground that part the vegetation classes, in metres.
const LOW: f64 = 0.5;
const MEDIUM: f64 = 2.0;
/// Points further below the ground than this are noise, in metres.
const BELOW: f64 = 1.0;
/// The most the filter lets the ground rise from one window to the next, in metres.
const MOST_RISE: f64 = 3.0;
/// A neighbourhood is flat when its thinnest spread is under this share of the whole.
const FLAT: f64 = 0.02;
/// A building grows from its flat points to points this close, this many
/// times: the edge of a roof where a wall meets it, the top of the wall.
const GROW: f64 = 0.6;
const GROW_STEPS: usize = 3;
/// Neighbours are looked for this far, in metres; a flat patch needs this many.
const REACH: f64 = 1.0;
const LEAST_NEIGHBOURS: usize = 6;

/// The eigenvalues of a symmetric 3x3 matrix, largest first.
pub fn eigen_sym3(m: [[f64; 3]; 3]) -> [f64; 3] {
    let p1 = m[0][1] * m[0][1] + m[0][2] * m[0][2] + m[1][2] * m[1][2];
    if p1 < 1e-30 {
        let mut e = [m[0][0], m[1][1], m[2][2]];
        e.sort_by(|a, b| b.total_cmp(a));
        return e;
    }
    let q = (m[0][0] + m[1][1] + m[2][2]) / 3.0;
    let p2 = (m[0][0] - q).powi(2) + (m[1][1] - q).powi(2) + (m[2][2] - q).powi(2) + 2.0 * p1;
    let p = (p2 / 6.0).sqrt();
    if p < 1e-300 {
        return [q; 3];
    }
    let b = |i: usize, j: usize| (m[i][j] - if i == j { q } else { 0.0 }) / p;
    let det = b(0, 0) * (b(1, 1) * b(2, 2) - b(1, 2) * b(2, 1)) - b(0, 1) * (b(1, 0) * b(2, 2) - b(1, 2) * b(2, 0)) + b(0, 2) * (b(1, 0) * b(2, 1) - b(1, 1) * b(2, 0));
    let phi = (det / 2.0).clamp(-1.0, 1.0).acos() / 3.0;
    let e1 = q + 2.0 * p * phi.cos();
    let e3 = q + 2.0 * p * (phi + 2.0 * PI / 3.0).cos();
    [e1, 3.0 * q - e1 - e3, e3]
}

/// The lowest (or highest) value within `half` cells along each line of a
/// grid, in one pass a line (a monotonic queue).
fn slide(values: &[f32], cols: usize, rows: usize, half: usize, low: bool, along_rows: bool) -> Vec<f32> {
    let mut out = values.to_vec();
    let (lines, len) = if along_rows { (rows, cols) } else { (cols, rows) };
    let at = |line: usize, i: usize| if along_rows { line * cols + i } else { i * cols + line };
    let better = |a: f32, b: f32| if low { a <= b } else { a >= b };
    let mut queue: VecDeque<usize> = VecDeque::new();
    for line in 0..lines {
        queue.clear();
        let mut next = 0;
        for i in 0..len {
            let reach = (i + half).min(len - 1);
            while next <= reach {
                let v = values[at(line, next)];
                while queue.back().is_some_and(|&j| better(v, values[at(line, j)])) {
                    queue.pop_back();
                }
                queue.push_back(next);
                next += 1;
            }
            while queue.front().is_some_and(|&j| j + half < i) {
                queue.pop_front();
            }
            if let Some(&j) = queue.front() {
                out[at(line, i)] = values[at(line, j)];
            }
        }
    }
    out
}

/// A square window's lowest (or highest) value round each cell.
fn square(values: &[f32], cols: usize, rows: usize, half: usize, low: bool) -> Vec<f32> {
    let rows_done = slide(values, cols, rows, half, low, true);
    slide(&rows_done, cols, rows, half, low, false)
}

/// Fill cells holding nothing from their neighbours, a ring at a time, up to `rings` rings.
fn fill(values: &mut [f32], cols: usize, rows: usize, rings: usize) {
    for _ in 0..rings {
        let mut changed = false;
        let before = values.to_vec();
        for r in 0..rows {
            for c in 0..cols {
                if !before[r * cols + c].is_nan() {
                    continue;
                }
                let (mut sum, mut n) = (0.0f64, 0u32);
                for rr in r.saturating_sub(1)..=(r + 1).min(rows - 1) {
                    for cc in c.saturating_sub(1)..=(c + 1).min(cols - 1) {
                        let v = before[rr * cols + cc];
                        if !v.is_nan() {
                            sum += f64::from(v);
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    values[r * cols + c] = (sum / f64::from(n)) as f32;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// Where most of a cloud lies in plan: the 0.1% and 99.9% of a sample of
/// its points each way, widened by `margin`, so a stray point far away does
/// not stretch the ground grid over empty land.
fn robust_bounds(cloud: &dyn Cloud, margin: f64) -> Option<([f64; 3], [f64; 3])> {
    let (lo, hi) = cloud.bounds()?;
    let stride = (cloud.count() / 200_000).max(1) as usize;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    let mut k = 0usize;
    cloud.each(&mut |c| {
        for w in &c.world {
            if k % stride == 0 && w.iter().all(|v| v.is_finite()) {
                xs.push(w[0]);
                ys.push(w[1]);
            }
            k += 1;
        }
        xs.len() < 400_000
    });
    if xs.is_empty() {
        return Some((lo, hi));
    }
    xs.sort_by(f64::total_cmp);
    ys.sort_by(f64::total_cmp);
    let q = |v: &[f64], f: f64| v.get(((v.len() - 1) as f64 * f).round() as usize).copied().unwrap_or(0.0);
    let a = [(q(&xs, 0.001) - margin).max(lo[0]), (q(&ys, 0.001) - margin).max(lo[1]), lo[2]];
    let b = [(q(&xs, 0.999) + margin).min(hi[0]), (q(&ys, 0.999) + margin).min(hi[1]), hi[2]];
    Some((a, b))
}

/// The ground under a cloud: a grid of the ground's height.
pub fn ground_grid(cloud: &dyn Cloud, cell: f64, slope: f64, window: f64, progress: &mut dyn FnMut(f32)) -> Result<Option<Grid>, String> {
    let Some((lo, hi)) = robust_bounds(cloud, window.max(cell * 3.0)) else {
        return Ok(None);
    };
    // A cell too fine for the area is made as fine as a grid may be.
    let area = (hi[0] - lo[0]).max(1e-9) * (hi[1] - lo[1]).max(1e-9);
    let cell = cell.max((area / super::grid::MOST_CELLS as f64).sqrt() * 1.01);
    let mut grid = Grid::new([lo[0], lo[1]], [hi[0] + cell * 0.5, hi[1] + cell * 0.5], cell)?;
    let (cols, rows) = (grid.cols, grid.rows);
    cloud.each(&mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if matches!(c.class.get(i), Some(7 | 18)) {
                continue;
            }
            if let Some((col, row)) = grid.cell_of(w[0], w[1]) {
                let k = row * cols + col;
                let v = w[2] as f32;
                if let Some(slot) = grid.values.get_mut(k) {
                    if slot.is_nan() || v < *slot {
                        *slot = v;
                    }
                }
            }
        }
        true
    });
    progress(0.2);
    let mut surface = grid.values.clone();
    fill(&mut surface, cols, rows, 16);
    // Cells still empty stay out of the filter's way.
    let top = surface.iter().filter(|v| !v.is_nan()).fold(f32::MIN, |a, b| a.max(*b));
    for v in surface.iter_mut().filter(|v| v.is_nan()) {
        *v = top;
    }
    let mut lifted = vec![false; cols * rows];
    let mut previous = 0usize;
    let widest = ((window / cell).round() as usize).max(3);
    let mut size = 3usize;
    while size <= widest.max(3) {
        let half = size / 2;
        let opened = square(&square(&surface, cols, rows, half, true), cols, rows, half, false);
        let rise = if previous == 0 { 0.3 } else { (slope * (size - previous) as f64 * cell + 0.3).min(MOST_RISE) };
        for k in 0..surface.len() {
            if f64::from(surface[k] - opened[k]) > rise {
                lifted[k] = true;
            }
        }
        surface = opened;
        previous = size;
        size = size * 2 - 1;
    }
    // The ground: the lowest points of the cells the filter kept, the rest filled in.
    let mut ground: Vec<f32> = grid.values.iter().zip(&lifted).map(|(v, up)| if *up { f32::NAN } else { *v }).collect();
    fill(&mut ground, cols, rows, (widest * 2).min(512));
    grid.values = ground;
    progress(0.4);
    Ok(Some(grid))
}

/// Neighbours a flat patch is judged on, at most.
const PATCH: usize = 16;

/// Whether the points round a place lie on a flat patch.
fn flat(near: &Near, p: DVec3) -> bool {
    let found: Vec<usize> = near.nearest(p, PATCH).into_iter().filter(|(_, d)| *d <= REACH).map(|(i, _)| i).collect();
    if found.len() < LEAST_NEIGHBOURS {
        return false;
    }
    let pts: Vec<DVec3> = found.iter().filter_map(|i| near.point(*i)).collect();
    let mean = pts.iter().fold(DVec3::ZERO, |a, q| a + *q) / pts.len() as f64;
    let mut m = [[0.0f64; 3]; 3];
    for q in &pts {
        let d = *q - mean;
        let v = [d.x, d.y, d.z];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += v[i] * v[j];
            }
        }
    }
    let e = eigen_sym3(m);
    let sum = e[0] + e[1] + e[2];
    sum > 0.0 && e[2].max(0.0) / sum < FLAT
}

pub fn classify(cloud: &dyn Cloud, cell: f64, slope: f64, window: f64, tolerance: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let cell = if cell.is_finite() { cell.clamp(0.1, 20.0) } else { 1.0 };
    let slope = if slope.is_finite() { slope.clamp(0.01, 5.0) } else { 0.3 };
    let window = if window.is_finite() { window.clamp(3.0, 500.0) } else { 33.0 };
    let tolerance = if tolerance.is_finite() { tolerance.clamp(0.01, 5.0) } else { 0.3 };
    let Some(ground) = ground_grid(cloud, cell, slope, window, progress)? else {
        return Ok(Outcome { message: "The cloud has no points.".into(), ..Outcome::default() });
    };
    let height = |w: DVec3| ground.at(w.x, w.y).map(|g| w.z - f64::from(g));
    // Only tiles that hold points.
    let all = super::occupied_tiles(cloud);
    let mut shown = 0.0f32;
    let mut changes = super::ClassChanges::default();
    let mut counts = [0u64; 8];
    for (done, (a, b)) in all.iter().enumerate() {
        let t = gather(cloud, *a, *b, REACH * 2.0);
        // Only points standing high can be buildings: only they need neighbours.
        let mut slot: Vec<Option<usize>> = Vec::with_capacity(t.world.len());
        let mut high: Vec<DVec3> = Vec::new();
        for w in &t.world {
            if height(*w).is_some_and(|h| h > MEDIUM - REACH) {
                slot.push(Some(high.len()));
                high.push(*w);
            } else {
                slot.push(None);
            }
        }
        let near = Near::build(&high, Near::cell_for(high.len(), (super::TILE + 4.0 * REACH).powi(2), PATCH, 0.02, REACH));
        let mut built: Vec<bool> = high.iter().map(|p| flat(&near, *p)).collect();
        for _ in 0..GROW_STEPS {
            let before = built.clone();
            for (k, p) in high.iter().enumerate() {
                if !before[k] && near.any_within(*p, GROW, |j| before.get(j).copied().unwrap_or(false)) {
                    built[k] = true;
                }
            }
        }
        let building = |k: usize| built.get(k).copied().unwrap_or(false);
        for (i, w) in t.world.iter().enumerate() {
            if !t.own.get(i).copied().unwrap_or(false) {
                continue;
            }
            let old = t.class.get(i).copied().unwrap_or(0);
            if matches!(old, 7 | 18) {
                continue;
            }
            let class = match height(*w) {
                None => old,
                Some(h) if h < -BELOW => 7,
                Some(h) if h <= tolerance => 2,
                Some(h) if h < LOW => 3,
                Some(h) if h < MEDIUM => 4,
                Some(_) if slot.get(i).copied().flatten().is_some_and(building) => 6,
                Some(_) => 5,
            };
            counts[usize::from(class.min(7))] += 1;
            if class != old {
                if let Some(&(node, at)) = t.at.get(i) {
                    changes.push(node, at, class);
                }
            }
        }
        let now = 0.4 + 0.6 * (done + 1) as f32 / all.len().max(1) as f32;
        if now - shown >= 0.01 || done + 1 == all.len() {
            shown = now;
            progress(now);
        }
    }
    let message = format!(
        "Classified: {} ground, {} low, {} medium and {} high vegetation, {} building; {} points changed.",
        counts[2], counts[3], counts[4], counts[5], counts[6], changes.len()
    );
    let mut message = message;
    if ground.cell > cell * 1.0001 {
        message.push_str(&format!(" The ground grid's cell was widened to {:.2} m to fit the cloud's area.", ground.cell));
    }
    changes.shrink();
    Ok(Outcome { message, changes, ..Outcome::default() })
}
