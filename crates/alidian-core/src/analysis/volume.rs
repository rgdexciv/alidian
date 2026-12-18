//! Volumes from a grid within a polygon: against a level, another surface
//! or a sloping base. A cell counts when its middle lies in the polygon;
//! cells where either surface is unknown are counted as unknown area, never
//! as nothing.

use super::Grid;

/// What a volume is measured against.
pub enum Against<'a> {
    Level(f64),
    Surface(&'a Grid),
    /// A plane through `at` rising by `slope` per metre east and north.
    Plane { at: [f64; 3], slope: [f64; 2] },
}

/// Cut (ground above the reference), fill (below), their areas, the
/// polygon's area over the grid, and the part of it that is unknown.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Volume {
    pub cut: f64,
    pub fill: f64,
    pub net: f64,
    pub cut_area: f64,
    pub fill_area: f64,
    pub area: f64,
    pub unknown_area: f64,
    /// The polygon's area beyond the grid's edges: not measured.
    pub off_area: f64,
}

/// Whether a place lies inside a polygon (crossings of a ray to the east).
pub fn inside(x: f64, y: f64, polygon: &[[f64; 3]]) -> bool {
    let mut odd = false;
    let n = polygon.len();
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + n - 1) % n]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// The volume of a grid within a polygon against a reference.
pub fn volume(grid: &Grid, polygon: &[[f64; 3]], against: Against) -> Result<Volume, String> {
    let polygon: Vec<[f64; 3]> = polygon.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if polygon.len() < 3 {
        return Err("A volume needs a polygon of three corners or more.".into());
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &polygon {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let cell = grid.cell;
    let a = cell * cell;
    // Columns and rows are kept on the grid in f64 before they become
    // indexes, so a far corner can neither wrap nor overflow them.
    let (last_col, last_row) = (grid.cols.saturating_sub(1) as f64, grid.rows.saturating_sub(1) as f64);
    let col = |x: f64| ((x - grid.origin[0]) / cell - 0.5).floor().clamp(0.0, last_col) as usize;
    let row = |y: f64| ((y - grid.origin[1]) / cell - 0.5).floor().clamp(0.0, last_row) as usize;
    let (c0, c1) = (col(lo[0]), (col(hi[0]) + 1).min(grid.cols.saturating_sub(1)));
    let (r0, r1) = (row(lo[1]), (row(hi[1]) + 1).min(grid.rows.saturating_sub(1)));
    let mut v = Volume::default();
    let mut cells = 0usize;
    if grid.cols > 0 && grid.rows > 0 && c0 <= c1 && r0 <= r1 && lo[0] <= grid.origin[0] + grid.cols as f64 * cell && lo[1] <= grid.origin[1] + grid.rows as f64 * cell {
        for r in r0..=r1 {
            for c in c0..=c1 {
                let [x, y] = grid.centre(c, r);
                if !inside(x, y, &polygon) {
                    continue;
                }
                cells += 1;
                v.area += a;
                let reference = match &against {
                    Against::Level(z) => Some(*z),
                    Against::Surface(other) => other.sample(x, y).map(f64::from),
                    Against::Plane { at, slope } => Some(at[2] + slope[0] * (x - at[0]) + slope[1] * (y - at[1])),
                };
                let (Some(z), Some(base)) = (grid.get(c, r), reference) else {
                    v.unknown_area += a;
                    continue;
                };
                let d = f64::from(z) - base;
                if d > 0.0 {
                    v.cut += d * a;
                    v.cut_area += a;
                } else if d < 0.0 {
                    v.fill -= d * a;
                    v.fill_area += a;
                }
            }
        }
    }
    if cells == 0 {
        return Err("The polygon holds no cell of the grid: draw it over the ground, or use a finer DTM.".into());
    }
    v.net = v.cut - v.fill;
    // The part of the polygon beyond the grid's edges is not measured: say how much.
    let ring: Vec<[f64; 2]> = polygon.iter().map(|p| [p[0], p[1]]).collect();
    let (x0, y0) = (grid.origin[0], grid.origin[1]);
    let (x1, y1) = (x0 + grid.cols as f64 * cell, y0 + grid.rows as f64 * cell);
    let on = [
        &(|p: [f64; 2]| p[0] - x0) as &dyn Fn([f64; 2]) -> f64,
        &|p: [f64; 2]| x1 - p[0],
        &|p: [f64; 2]| p[1] - y0,
        &|p: [f64; 2]| y1 - p[1],
    ]
    .into_iter()
    .fold(ring.clone(), |kept, side| clip(&kept, side));
    let whole = area_of(&ring);
    let off = whole - area_of(&on);
    v.off_area = if off > 1e-9 * whole.max(1.0) { off } else { 0.0 };
    Ok(v)
}

/// The area of a polygon in plan (the shoelace formula, taken from its first corner).
fn area_of(ring: &[[f64; 2]]) -> f64 {
    let Some(first) = ring.first() else {
        return 0.0;
    };
    let twice: f64 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| (a[0] - first[0]) * (b[1] - first[1]) - (b[0] - first[0]) * (a[1] - first[1])).sum();
    (twice * 0.5).abs()
}

/// The part of a polygon on the side where `side` is not negative (one
/// pass of Sutherland and Hodgman's clipping).
fn clip(ring: &[[f64; 2]], side: &dyn Fn([f64; 2]) -> f64) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(ring.len() + 4);
    for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let (da, db) = (side(*a), side(*b));
        if da >= 0.0 {
            out.push(*a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    out
}

/// A stockpile: the volume above the plane that best fits the grid's
/// heights along the polygon's edge (a pile on sloping ground is measured
/// from the slope, not from a level).
pub fn stockpile(grid: &Grid, polygon: &[[f64; 3]]) -> Result<Volume, String> {
    let polygon: Vec<[f64; 3]> = polygon.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if polygon.len() < 3 {
        return Err("A stockpile needs a polygon of three corners or more.".into());
    }
    // The ground along the edge, every half cell.
    let mut edge: Vec<[f64; 3]> = Vec::new();
    let n = polygon.len();
    for i in 0..n {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = ((len / (grid.cell * 0.5)).ceil() as usize).clamp(1, 100_000);
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            let (x, y) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            if let Some(z) = grid.sample(x, y) {
                edge.push([x, y, f64::from(z)]);
            }
        }
    }
    if edge.len() < 3 {
        return Err("The polygon's edge does not lie on known ground: draw it round the pile's foot.".into());
    }
    // Least squares: z = c + bx (x - mx) + by (y - my).
    let m = edge.iter().fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]).map(|v| v / edge.len() as f64);
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for p in &edge {
        let (dx, dy, dz) = (p[0] - m[0], p[1] - m[1], p[2] - m[2]);
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
        sxz += dx * dz;
        syz += dy * dz;
    }
    let det = sxx * syy - sxy * sxy;
    if !(det.abs() > 1e-12) {
        return Err("The polygon's edge is a line: a base cannot be fitted to it.".into());
    }
    let bx = (sxz * syy - syz * sxy) / det;
    let by = (syz * sxx - sxz * sxy) / det;
    volume(grid, &polygon, Against::Plane { at: m, slope: [bx, by] })
}
