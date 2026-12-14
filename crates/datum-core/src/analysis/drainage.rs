//! Water on a grid. Drainage: sinks filled by a priority flood (rising a
//! hair across flats, so every cell drains), each cell flowing to its
//! steepest lower neighbour (D8), water gathered downstream, and streams
//! traced where enough has gathered. Flooding: the ground below a water
//! level, everywhere or only what connects to a place.

use super::Grid;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, VecDeque};

/// The most stream lines one run may make.
pub const MOST_STREAMS: usize = 5_000;
/// The rise a filled flat gets from one cell to the next, so water crosses it.
const RISE: f64 = 1e-5;

const AROUND: [(i64, i64); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

/// The water a grid gathers, and the streams where enough has gathered.
#[derive(Clone, Debug)]
pub struct Drainage {
    /// How many cells' water passes through each cell (its own included).
    pub accumulation: Grid,
    pub streams: Vec<Vec<[f64; 3]>>,
    /// Where water leaves: cells with nowhere lower to go (col, row).
    pub outlets: Vec<(usize, usize)>,
}

#[derive(PartialEq)]
struct Low(f64, usize);
impl Eq for Low {}
impl PartialOrd for Low {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Low {
    // The lowest first (the heap is a max-heap), then the lower index.
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

fn step(cols: usize, rows: usize, k: usize, d: (i64, i64)) -> Option<usize> {
    let (c, r) = ((k % cols) as i64 + d.0, (k / cols) as i64 + d.1);
    (c >= 0 && r >= 0 && (c as usize) < cols && (r as usize) < rows).then(|| r as usize * cols + c as usize)
}

/// The grid with its sinks filled: every known cell has a way down to the
/// edge (or to a hole).
fn filled(grid: &Grid) -> Vec<f64> {
    let (cols, rows) = (grid.cols, grid.rows);
    let mut z: Vec<f64> = grid.values.iter().map(|v| f64::from(*v)).collect();
    let mut done = vec![false; z.len()];
    let mut heap = BinaryHeap::new();
    // The edge, and cells beside a hole, are where water leaves.
    for k in 0..z.len() {
        if z[k].is_nan() {
            done[k] = true;
            continue;
        }
        let open = AROUND.iter().any(|d| step(cols, rows, k, *d).is_none_or(|n| z[n].is_nan()));
        if open {
            heap.push(Low(z[k], k));
            done[k] = true;
        }
    }
    while let Some(Low(h, k)) = heap.pop() {
        for d in AROUND {
            let Some(n) = step(cols, rows, k, d) else {
                continue;
            };
            if done[n] {
                continue;
            }
            done[n] = true;
            if z[n] <= h {
                z[n] = h + RISE;
            }
            heap.push(Low(z[n], n));
        }
    }
    z
}

/// Each cell's steepest lower neighbour on the filled grid; none at the edge.
fn directions(grid: &Grid, z: &[f64]) -> Vec<Option<usize>> {
    let (cols, rows) = (grid.cols, grid.rows);
    (0..z.len())
        .map(|k| {
            if z[k].is_nan() {
                return None;
            }
            let mut best: Option<(f64, usize)> = None;
            for d in AROUND {
                let Some(n) = step(cols, rows, k, d) else {
                    continue;
                };
                if z[n].is_nan() {
                    continue;
                }
                let run = if d.0 != 0 && d.1 != 0 { std::f64::consts::SQRT_2 } else { 1.0 };
                let drop = (z[k] - z[n]) / run;
                if drop > 0.0 && best.is_none_or(|(b, _)| drop > b) {
                    best = Some((drop, n));
                }
            }
            best.map(|(_, n)| n)
        })
        .collect()
}

/// Drainage of a grid; streams where at least `threshold` cells' water gathers.
pub fn drainage(grid: &Grid, threshold: usize) -> Result<Drainage, String> {
    if grid.values.iter().all(|v| v.is_nan()) {
        return Err("The grid has no known cells.".into());
    }
    let (cols, rows) = (grid.cols, grid.rows);
    let z = filled(grid);
    let down = directions(grid, &z);
    // Gather from the highest cells down.
    let mut order: Vec<usize> = (0..z.len()).filter(|k| !z[*k].is_nan()).collect();
    order.sort_by(|a, b| z[*b].total_cmp(&z[*a]));
    let mut acc = vec![0.0f64; z.len()];
    for &k in &order {
        acc[k] += 1.0;
        if let Some(n) = down[k] {
            acc[n] += acc[k];
        }
    }
    let threshold = threshold.max(2) as f64;
    // Streams start where enough water gathers and no stream flows in.
    let stream = |k: usize| acc[k] >= threshold;
    let mut fed = vec![false; z.len()];
    for k in 0..z.len() {
        if stream(k) {
            if let Some(n) = down[k] {
                fed[n] = true;
            }
        }
    }
    let mut taken = vec![false; z.len()];
    let mut streams = Vec::new();
    for &k in &order {
        if !stream(k) || fed[k] || streams.len() >= MOST_STREAMS {
            continue;
        }
        let mut line = Vec::new();
        let mut at = k;
        loop {
            let [x, y] = grid.centre(at % cols, at / cols);
            line.push([x, y, f64::from(grid.values.get(at).copied().unwrap_or(f32::NAN))]);
            if taken[at] {
                break;
            }
            taken[at] = true;
            match down[at] {
                Some(n) if line.len() <= cols * rows => at = n,
                _ => break,
            }
        }
        let plan: Vec<[f64; 2]> = line.iter().map(|p| [p[0], p[1]]).collect();
        let kept = super::contour::simplify(&plan, grid.cell * 0.25);
        let line: Vec<[f64; 3]> = kept.iter().filter_map(|p| grid.at(p[0], p[1]).map(|z| [p[0], p[1], f64::from(z)])).collect();
        if line.len() >= 2 {
            streams.push(line);
        }
    }
    let mut accumulation = grid.clone();
    for (k, v) in accumulation.values.iter_mut().enumerate() {
        if !v.is_nan() {
            *v = acc[k] as f32;
        }
    }
    let outlets = (0..z.len()).filter(|k| !z[*k].is_nan() && down[*k].is_none()).map(|k| (k % cols, k / cols)).collect();
    Ok(Drainage { accumulation, streams, outlets })
}

/// The ground under a water level: depth a cell, area and volume.
#[derive(Clone, Debug)]
pub struct Flood {
    pub depth: Grid,
    pub area: f64,
    pub volume: f64,
}

/// Flood a grid to `level`: every cell below it, or (with `from`) only the
/// cells below it that connect to that place.
pub fn flood(grid: &Grid, level: f64, from: Option<[f64; 2]>) -> Result<Flood, String> {
    if !level.is_finite() {
        return Err("The water level must be a number.".into());
    }
    let (cols, rows) = (grid.cols, grid.rows);
    let wet = |k: usize| grid.values.get(k).is_some_and(|v| !v.is_nan() && f64::from(*v) < level);
    let mut under = vec![false; cols * rows];
    match from {
        None => {
            for (k, u) in under.iter_mut().enumerate() {
                *u = wet(k);
            }
        }
        Some(p) => {
            let (c, r) = grid.cell_of(p[0], p[1]).ok_or("That place is off the grid.")?;
            let start = r * cols + c;
            if !wet(start) {
                return Err("That place is above the water level (or unknown ground): pick one below it.".into());
            }
            let mut queue = VecDeque::from([start]);
            under[start] = true;
            while let Some(k) = queue.pop_front() {
                for d in AROUND {
                    if let Some(n) = step(cols, rows, k, d) {
                        if !under[n] && wet(n) {
                            under[n] = true;
                            queue.push_back(n);
                        }
                    }
                }
            }
        }
    }
    let a = grid.cell * grid.cell;
    let mut depth = grid.clone();
    let (mut area, mut volume) = (0.0, 0.0);
    for (k, v) in depth.values.iter_mut().enumerate() {
        if under[k] {
            let d = level - f64::from(*v);
            *v = d as f32;
            area += a;
            volume += d * a;
        } else {
            *v = f32::NAN;
        }
    }
    Ok(Flood { depth, area, volume })
}
