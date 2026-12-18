//! Grids worked out from grids: the difference of two surfaces (cut and
//! fill), and the ground's slope and aspect.

use super::Grid;

/// The slope of a grid at a cell: (east, north) rise per metre, from the
/// neighbours on each side (one side at an edge or next to a hole).
pub(crate) fn gradient(grid: &Grid, c: usize, r: usize) -> Option<(f64, f64)> {
    let here = f64::from(grid.get(c, r)?);
    let at = |dc: i64, dr: i64| -> Option<f64> {
        let (cc, rr) = (c as i64 + dc, r as i64 + dr);
        (cc >= 0 && rr >= 0).then(|| grid.get(cc as usize, rr as usize).map(f64::from)).flatten()
    };
    let d = |minus: Option<f64>, plus: Option<f64>| -> Option<f64> {
        match (minus, plus) {
            (Some(a), Some(b)) => Some((b - a) / (2.0 * grid.cell)),
            (None, Some(b)) => Some((b - here) / grid.cell),
            (Some(a), None) => Some((here - a) / grid.cell),
            _ => None,
        }
    };
    Some((d(at(-1, 0), at(1, 0))?, d(at(0, -1), at(0, 1))?))
}

/// A grid of the same shape, each cell worked out by `f` (unknown where it gives none).
fn map(grid: &Grid, f: impl Fn(usize, usize) -> Option<f32>) -> Grid {
    let mut out = grid.clone();
    for r in 0..grid.rows {
        for c in 0..grid.cols {
            out.set(c, r, f(c, r).unwrap_or(f32::NAN));
        }
    }
    out
}

/// The first surface minus the second, at the first's cells (the second
/// sampled there): positive where the first stands higher.
pub fn cut_fill(a: &Grid, b: &Grid) -> Result<Grid, String> {
    let out = map(a, |c, r| {
        let [x, y] = a.centre(c, r);
        Some(a.get(c, r)? - b.sample(x, y)?)
    });
    if out.values.iter().all(|v| v.is_nan()) {
        return Err("The two surfaces do not overlap: no cell is known in both.".into());
    }
    Ok(out)
}

/// The slope in degrees.
pub fn slope(grid: &Grid) -> Grid {
    map(grid, |c, r| gradient(grid, c, r).map(|(gx, gy)| (gx.hypot(gy)).atan().to_degrees() as f32))
}

/// The way the ground faces (downhill), in degrees clockwise from north;
/// unknown where it is flat.
pub fn aspect(grid: &Grid) -> Grid {
    map(grid, |c, r| {
        let (gx, gy) = gradient(grid, c, r)?;
        if gx.hypot(gy) < 1e-9 {
            return None;
        }
        // Downhill is against the gradient: east part -gx, north part -gy.
        Some((-gx).atan2(-gy).to_degrees().rem_euclid(360.0) as f32)
    })
}
