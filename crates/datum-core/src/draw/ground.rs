//! The ground under many places at once, for the tools that ask for it in
//! bulk (painting only ground or only what stands on it, Follow): one pass
//! over the points of a region into a grid, then each place is one lookup.
//! A cell's ground is the 10th percentile height of the points in it and in
//! the eight cells round it, as `grounds_at` takes the points within a metre.

use crate::session::Session;
use glam::{DVec2, DVec3};

/// Cells are at least this wide, in metres.
const CELL: f64 = 0.5;
/// At most this many cells: a bigger region gets bigger cells.
const MOST_CELLS: f64 = 1_000_000.0;

/// Ground heights on a grid over a region of the plan.
#[derive(Clone, Debug)]
pub struct GroundGrid {
    lo: DVec2,
    cell: f64,
    cols: usize,
    rows: usize,
    /// Each cell's ground; NaN where neither it nor a neighbour has a point.
    ground: Vec<f64>,
}

impl GroundGrid {
    /// A grid over `lo`..`hi` from the points `each` hands over (points
    /// outside the region are passed over).
    pub fn build(lo: DVec2, hi: DVec2, each: impl FnOnce(&mut dyn FnMut(DVec3))) -> GroundGrid {
        let size = (hi - lo).max(DVec2::splat(1e-9));
        let fine = (size.x * size.y / MOST_CELLS).sqrt();
        let cell = if fine.is_finite() { CELL.max(fine) } else { CELL };
        let cols = ((size.x / cell).ceil() as usize).clamp(1, 1 << 20);
        let rows = ((size.y / cell).ceil() as usize).clamp(1, 1 << 20);
        let mut grid = GroundGrid { lo, cell, cols, rows, ground: Vec::new() };
        // Each point's cell, then the heights sorted by cell (a counting sort).
        let mut found: Vec<(u32, f64)> = Vec::new();
        each(&mut |p: DVec3| {
            if let Some(k) = grid.index(p.truncate()).filter(|_| p.z.is_finite()) {
                found.push((k as u32, p.z));
            }
        });
        let cells = cols * rows;
        let mut start = vec![0u32; cells + 1];
        for &(k, _) in &found {
            if let Some(n) = start.get_mut(k as usize + 1) {
                *n += 1;
            }
        }
        for k in 0..cells {
            start[k + 1] += start[k];
        }
        let mut heights = vec![0.0f64; found.len()];
        let mut fill = start.clone();
        for &(k, z) in &found {
            if let Some(at) = fill.get_mut(k as usize) {
                if let Some(slot) = heights.get_mut(*at as usize) {
                    *slot = z;
                }
                *at += 1;
            }
        }
        drop(found);
        let mut ground = vec![f64::NAN; cells];
        let mut near: Vec<f64> = Vec::new();
        for r in 0..rows {
            for c in 0..cols {
                near.clear();
                for rr in r.saturating_sub(1)..=(r + 1).min(rows - 1) {
                    for cc in c.saturating_sub(1)..=(c + 1).min(cols - 1) {
                        let k = rr * cols + cc;
                        near.extend_from_slice(heights.get(start[k] as usize..start[k + 1] as usize).unwrap_or_default());
                    }
                }
                if !near.is_empty() {
                    let tenth = near.len() / 10;
                    let (_, at, _) = near.select_nth_unstable_by(tenth, f64::total_cmp);
                    ground[r * cols + c] = *at;
                }
            }
        }
        grid.ground = ground;
        grid
    }

    /// The cell holding a place, when it is on the grid.
    fn index(&self, p: DVec2) -> Option<usize> {
        let c = ((p.x - self.lo.x) / self.cell).floor();
        let r = ((p.y - self.lo.y) / self.cell).floor();
        (c >= 0.0 && r >= 0.0 && (c as usize) < self.cols && (r as usize) < self.rows).then(|| r as usize * self.cols + c as usize)
    }

    /// The ground under a place; `None` off the grid or where there are no points.
    pub fn at(&self, p: DVec2) -> Option<f64> {
        self.index(p).and_then(|k| self.ground.get(k)).copied().filter(|g| !g.is_nan())
    }
}

impl Session {
    /// The ground over a region of the plan, from every loaded point of the
    /// shown scenes in and around it.
    pub(crate) fn ground_grid(&self, lo: DVec2, hi: DVec2) -> GroundGrid {
        let (lo, hi) = (lo - DVec2::splat(CELL), hi + DVec2::splat(CELL));
        GroundGrid::build(lo, hi, |each| self.points_near(&[(lo, hi)], each))
    }
}
