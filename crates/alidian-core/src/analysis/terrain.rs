//! Terrain from points. A DTM is made from the ground points (class 2): each
//! cell takes the mean height of its ground points, carried to the cell's
//! middle by the slope round it (so a sloped plane is matched exactly, where
//! the lowest point a cell would sit low by up to the slope times the cell);
//! drawn breaklines set the cells they cross; cells with no ground are filled
//! from their neighbours, ring by ring, as far as the owner allows. A DSM is
//! the highest point a cell, noise left out.

use super::{Cloud, Grid, NamedGrid, Outcome, Table};

/// The label of drawn lines burned into a DTM.
pub const BREAKLINE: &str = "breakline";

/// A cell size that can be used: 5 cm to 100 m; 1 m otherwise.
fn sane_cell(cell: f64) -> f64 {
    if cell.is_finite() && cell > 0.0 {
        cell.clamp(0.05, 100.0)
    } else {
        1.0
    }
}

fn noise(class: Option<&u8>) -> bool {
    matches!(class, Some(7 | 18))
}

/// An empty grid over the cloud's plan.
/// Where the points a grid is made from lie in plan (the DTM's ground,
/// the DSM's points without noise), so far stray points do not stretch it.
fn bounds_where(cloud: &dyn Cloud, keep: &dyn Fn(Option<&u8>) -> bool) -> Option<([f64; 2], [f64; 2])> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    cloud.each(&mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if keep(c.class.get(i)) && w[0].is_finite() && w[1].is_finite() {
                lo = [lo[0].min(w[0]), lo[1].min(w[1])];
                hi = [hi[0].max(w[0]), hi[1].max(w[1])];
            }
        }
        true
    });
    (lo[0] <= hi[0] && lo[1] <= hi[1]).then_some((lo, hi))
}

fn grid_over(cloud: &dyn Cloud, cell: f64, keep: &dyn Fn(Option<&u8>) -> bool, none: &str) -> Result<Grid, String> {
    let (lo, hi) = bounds_where(cloud, keep).ok_or_else(|| none.to_string())?;
    let need = ((hi[0] - lo[0]) / cell).ceil().max(1.0) * ((hi[1] - lo[1]) / cell).ceil().max(1.0);
    if need > super::grid::MOST_CELLS as f64 {
        let fits = (((hi[0] - lo[0]) * (hi[1] - lo[1])) / super::grid::MOST_CELLS as f64).sqrt();
        return Err(format!("A {cell} m grid over this cloud would hold {need:.0} cells, more than {}. Use a cell of {:.2} m or more.", super::grid::MOST_CELLS, fits.max(0.01) * 1.01));
    }
    Grid::new([lo[0], lo[1]], [hi[0] + cell * 1e-6, hi[1] + cell * 1e-6], cell)
}

/// Fill unknown cells from known neighbours, ring by ring, for `rings`
/// rings: each takes the inverse-distance mean of its known neighbours.
/// Returns how many cells were filled.
pub fn fill_gaps(grid: &mut Grid, rings: usize) -> usize {
    let (cols, rows) = (grid.cols, grid.rows);
    let known = |g: &Grid, c: usize, r: usize| g.values.get(r * cols + c).is_some_and(|v| !v.is_nan());
    let around = |c: usize, r: usize| {
        let mut out = [(0usize, 0usize, 0.0f64); 8];
        let mut n = 0;
        for (dc, dr) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
            let (cc, rr) = (c as i64 + dc, r as i64 + dr);
            if cc >= 0 && rr >= 0 && (cc as usize) < cols && (rr as usize) < rows {
                out[n] = (cc as usize, rr as usize, if dc != 0 && dr != 0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 });
                n += 1;
            }
        }
        (out, n)
    };
    let mut front: Vec<(usize, usize)> = Vec::new();
    for r in 0..rows {
        for c in 0..cols {
            if !known(grid, c, r) {
                let (nb, n) = around(c, r);
                if nb[..n].iter().any(|(cc, rr, _)| known(grid, *cc, *rr)) {
                    front.push((c, r));
                }
            }
        }
    }
    let mut filled = 0;
    for _ in 0..rings {
        if front.is_empty() {
            break;
        }
        let mut set = Vec::with_capacity(front.len());
        for &(c, r) in &front {
            if known(grid, c, r) {
                continue;
            }
            let (nb, n) = around(c, r);
            let (mut sum, mut weight) = (0.0f64, 0.0f64);
            for &(cc, rr, w) in &nb[..n] {
                if let Some(v) = grid.get(cc, rr) {
                    sum += f64::from(v) * w;
                    weight += w;
                }
            }
            if weight > 0.0 {
                set.push((c, r, (sum / weight) as f32));
            }
        }
        let mut next = Vec::new();
        for &(c, r, v) in &set {
            if !known(grid, c, r) {
                grid.set(c, r, v);
                filled += 1;
            }
        }
        for &(c, r, _) in &set {
            let (nb, n) = around(c, r);
            for &(cc, rr, _) in &nb[..n] {
                if !known(grid, cc, rr) {
                    next.push((cc, rr));
                }
            }
        }
        next.sort_unstable();
        next.dedup();
        front = next;
    }
    filled
}

/// Set the cells a line crosses to its height there, stepping at half a
/// cell along the part of each segment over the grid. Returns the cells set.
pub fn burn(grid: &mut Grid, line: &[[f64; 3]]) -> usize {
    let (x0, y0) = (grid.origin[0], grid.origin[1]);
    let (x1, y1) = (x0 + grid.cols as f64 * grid.cell, y0 + grid.rows as f64 * grid.cell);
    let mut set = 0;
    for pair in line.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if !a.iter().chain(&b).all(|v| v.is_finite()) {
            continue;
        }
        // The part of the segment over the grid (Liang–Barsky).
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        let mut inside = true;
        for (p, q) in [(-dx, a[0] - x0), (dx, x1 - a[0]), (-dy, a[1] - y0), (dy, y1 - a[1])] {
            if p == 0.0 {
                if q < 0.0 {
                    inside = false;
                }
            } else {
                let t = q / p;
                if p < 0.0 {
                    t0 = t0.max(t);
                } else {
                    t1 = t1.min(t);
                }
            }
        }
        if !inside || t0 > t1 {
            continue;
        }
        let length = (dx * dx + dy * dy).sqrt() * (t1 - t0);
        let steps = ((length / (grid.cell * 0.5)).ceil() as usize).max(1);
        let mut last = None;
        for k in 0..=steps {
            let t = t0 + (t1 - t0) * k as f64 / steps as f64;
            let (x, y, z) = (a[0] + dx * t, a[1] + dy * t, a[2] + (b[2] - a[2]) * t);
            if let Some((c, r)) = grid.cell_of(x, y) {
                grid.set(c, r, z as f32);
                if last != Some((c, r)) {
                    set += 1;
                    last = Some((c, r));
                }
            }
        }
    }
    set
}

pub fn dtm(cloud: &dyn Cloud, cell: f64, fill: f64, breaklines: &[Vec<[f64; 3]>], progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let cell = sane_cell(cell);
    let fill = if fill.is_finite() { fill.clamp(0.0, 1000.0) } else { 10.0 };
    let mut grid = grid_over(cloud, cell, &|c| c == Some(&2), "Classify the cloud first: the DTM is made from its ground points (class 2), and this cloud has none.")?;
    let (cols, rows, n) = (grid.cols, grid.rows, grid.values.len());
    // Each cell's ground points: how many, and their mean height and place in the cell.
    let mut count = vec![0u32; n];
    let mut mean = vec![[0.0f32; 3]; n];
    let total = cloud.count().max(1);
    let mut seen = 0u64;
    cloud.each(&mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if c.class.get(i) != Some(&2) {
                continue;
            }
            let Some((col, row)) = grid.cell_of(w[0], w[1]) else {
                continue;
            };
            let k = row * cols + col;
            let [cx, cy] = grid.centre(col, row);
            if let (Some(m), Some(nk)) = (mean.get_mut(k), count.get_mut(k)) {
                *nk = nk.saturating_add(1);
                let f = 1.0 / *nk as f32;
                let at = [(w[0] - cx) as f32, (w[1] - cy) as f32, w[2] as f32];
                for (slot, v) in m.iter_mut().zip(at) {
                    *slot += (v - *slot) * f;
                }
            }
        }
        seen += c.world.len() as u64;
        progress(0.7 * (seen as f32 / total as f32).min(1.0));
        true
    });
    let ground = count.iter().filter(|n| **n > 0).count();
    if ground == 0 {
        return Err("Classify the cloud first: the DTM is made from its ground points (class 2), and this cloud has none.".into());
    }
    // The slope round each cell carries its mean height to its middle.
    let at = |c: usize, r: usize| -> Option<[f32; 3]> { (count.get(r * cols + c).copied().unwrap_or(0) > 0).then(|| mean.get(r * cols + c).copied()).flatten() };
    for r in 0..grid.rows {
        for c in 0..cols {
            let Some(m) = at(c, r) else {
                continue;
            };
            let slope = |a: Option<([f32; 3], f64)>, b: Option<([f32; 3], f64)>, axis: usize| -> f64 {
                match (a, b) {
                    (Some((pa, oa)), Some((pb, ob))) => {
                        let run = (ob + f64::from(pb[axis])) - (oa + f64::from(pa[axis]));
                        // Means closer than half a cell make noise into slope.
                        if run.abs() >= cell * 0.5 {
                            f64::from(pb[2] - pa[2]) / run
                        } else {
                            0.0
                        }
                    }
                    _ => 0.0,
                }
            };
            let here = Some((m, 0.0));
            let side = |dc: i64, dr: i64, axis: usize| -> Option<([f32; 3], f64)> {
                let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                if cc < 0 || rr < 0 || cc as usize >= cols || rr as usize >= rows {
                    return None;
                }
                at(cc as usize, rr as usize).map(|p| (p, (if axis == 0 { dc } else { dr }) as f64 * cell))
            };
            // A slope is carried from both sides where it can be, else from
            // one; either way only across means at least half a cell apart.
            let pick = |a: Option<([f32; 3], f64)>, b: Option<([f32; 3], f64)>, axis: usize| match (a, b) {
                (Some(_), Some(_)) => slope(a, b, axis),
                (None, Some(_)) => slope(here, b, axis),
                (Some(_), None) => slope(a, here, axis),
                _ => 0.0,
            };
            let gx = pick(side(-1, 0, 0), side(1, 0, 0), 0);
            let gy = pick(side(0, -1, 1), side(0, 1, 1), 1);
            let z = f64::from(m[2]) - gx * f64::from(m[0]) - gy * f64::from(m[1]);
            grid.set(c, r, z as f32);
        }
    }
    drop(mean);
    drop(count);
    let mut burned = 0;
    for line in breaklines.iter().take(10_000) {
        burned += burn(&mut grid, line);
    }
    progress(0.85);
    let filled = fill_gaps(&mut grid, (fill / cell).floor() as usize);
    let unknown = grid.values.iter().filter(|v| v.is_nan()).count();
    let st = grid.stats();
    let message = format!(
        "DTM of {} × {} cells of {cell} m: {ground} from ground points, {filled} filled within {fill} m{}, {unknown} left unknown; heights {:.2} to {:.2} m.",
        grid.cols,
        grid.rows,
        if breaklines.is_empty() { String::new() } else { format!(", {burned} set along {} breaklines", breaklines.len()) },
        st.min,
        st.max
    );
    let table = Table { title: "DTM".into(), columns: vec!["Measure".into(), "Value".into()], rows: vec![vec!["Cells".into(), format!("{} × {}", grid.cols, grid.rows)], vec!["Cell".into(), format!("{cell} m")], vec!["From ground points".into(), ground.to_string()], vec!["Filled".into(), filled.to_string()], vec!["Unknown".into(), unknown.to_string()], vec!["Lowest".into(), format!("{:.3} m", st.min)], vec!["Highest".into(), format!("{:.3} m", st.max)]] };
    progress(1.0);
    Ok(Outcome { message, tables: vec![table], grids: vec![NamedGrid { name: "DTM".into(), grid }], ..Outcome::default() })
}

pub fn dsm(cloud: &dyn Cloud, cell: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let cell = sane_cell(cell);
    let mut grid = grid_over(cloud, cell, &|c| !noise(c), "The cloud has no points but noise.")?;
    let cols = grid.cols;
    let total = cloud.count().max(1);
    let mut seen = 0u64;
    cloud.each(&mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if noise(c.class.get(i)) {
                continue;
            }
            if let Some((col, row)) = grid.cell_of(w[0], w[1]) {
                if let Some(slot) = grid.values.get_mut(row * cols + col) {
                    let v = w[2] as f32;
                    if slot.is_nan() || v > *slot {
                        *slot = v;
                    }
                }
            }
        }
        seen += c.world.len() as u64;
        progress(0.9 * (seen as f32 / total as f32).min(1.0));
        true
    });
    let known = grid.values.iter().filter(|v| !v.is_nan()).count();
    if known == 0 {
        return Err("The cloud has no points but noise.".into());
    }
    let filled = fill_gaps(&mut grid, 1);
    let st = grid.stats();
    let message = format!("DSM of {} × {} cells of {cell} m: {known} from points, {filled} one-cell gaps filled; heights {:.2} to {:.2} m.", grid.cols, grid.rows, st.min, st.max);
    progress(1.0);
    Ok(Outcome { message, grids: vec![NamedGrid { name: "DSM".into(), grid }], ..Outcome::default() })
}
