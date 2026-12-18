//! Breaklines traced from a DTM: cells where the ground's slope turns
//! sharply across them (the surface's direction on one side against the
//! other), thinned to lines one cell wide, followed from end to end, and
//! simplified. No line crosses a hole.

use super::Grid;
use glam::DVec3;

/// Lines shorter than this many cells are left out.
const LEAST_CELLS: usize = 3;
/// The most breaklines one run may make.
pub const MOST_LINES: usize = 5_000;

/// The direction a grid's surface faces at a cell, from the cells `span`
/// away on each side: about a metre, so a fine grid's roughness is not
/// read as the ground turning.
fn normal(grid: &Grid, c: usize, r: usize, span: usize) -> Option<[f32; 3]> {
    if c < span || r < span || c + span >= grid.cols || r + span >= grid.rows {
        return None;
    }
    let (w, e, s, n) = (grid.get(c - span, r)?, grid.get(c + span, r)?, grid.get(c, r - span)?, grid.get(c, r + span)?);
    let run = 2.0 * grid.cell * span as f64;
    let n = DVec3::new(-f64::from(e - w) / run, -f64::from(n - s) / run, 1.0).normalize();
    Some([n.x as f32, n.y as f32, n.z as f32])
}

/// Zhang–Suen thinning of a mask to lines one cell wide.
fn thin(mask: &mut [bool], cols: usize, rows: usize) {
    let at = |m: &[bool], c: i64, r: i64| c >= 0 && r >= 0 && (c as usize) < cols && (r as usize) < rows && m.get(r as usize * cols + c as usize).copied().unwrap_or(false);
    loop {
        let mut changed = false;
        for pass in 0..2 {
            let mut gone = Vec::new();
            for r in 0..rows as i64 {
                for c in 0..cols as i64 {
                    if !at(mask, c, r) {
                        continue;
                    }
                    // Neighbours clockwise from north: p2 .. p9.
                    let p = [at(mask, c, r + 1), at(mask, c + 1, r + 1), at(mask, c + 1, r), at(mask, c + 1, r - 1), at(mask, c, r - 1), at(mask, c - 1, r - 1), at(mask, c - 1, r), at(mask, c - 1, r + 1)];
                    let b = p.iter().filter(|x| **x).count();
                    let a = (0..8).filter(|&i| !p[i] && p[(i + 1) % 8]).count();
                    let cond = if pass == 0 { !(p[0] && p[2] && p[4]) && !(p[2] && p[4] && p[6]) } else { !(p[0] && p[2] && p[6]) && !(p[0] && p[4] && p[6]) };
                    if (2..=6).contains(&b) && a == 1 && cond {
                        gone.push(r as usize * cols + c as usize);
                    }
                }
            }
            for k in &gone {
                if let Some(m) = mask.get_mut(*k) {
                    *m = false;
                }
            }
            changed |= !gone.is_empty();
        }
        if !changed {
            break;
        }
    }
}

/// The breaklines of a grid where its slope turns by more than `degrees`
/// across a cell, as lines of points (cell middles at their heights).
pub fn breaklines(grid: &Grid, degrees: f64) -> Vec<Vec<[f64; 3]>> {
    let degrees = if degrees.is_finite() { degrees.clamp(1.0, 89.0) } else { 20.0 };
    let limit = degrees.to_radians().cos();
    let (cols, rows) = (grid.cols, grid.rows);
    let span = ((1.0 / grid.cell).round() as usize).clamp(1, 16);
    let normals: Vec<Option<[f32; 3]>> = (0..rows).flat_map(|r| (0..cols).map(move |c| (c, r))).map(|(c, r)| normal(grid, c, r, span)).collect();
    let n = |c: i64, r: i64| -> Option<DVec3> { (c >= 0 && r >= 0 && (c as usize) < cols && (r as usize) < rows).then(|| normals.get(r as usize * cols + c as usize).copied().flatten().map(|v| DVec3::new(f64::from(v[0]), f64::from(v[1]), f64::from(v[2])))).flatten() };
    let s = span as i64;
    let mut mask = vec![false; cols * rows];
    for r in 0..rows {
        for c in 0..cols {
            let (ci, ri) = (c as i64, r as i64);
            // The surface on either side, across each of four directions.
            let turned = [((-1, 0), (1, 0)), ((0, -1), (0, 1)), ((-1, -1), (1, 1)), ((-1, 1), (1, -1))]
                .iter()
                .any(|((ac, ar), (bc, br))| matches!((n(ci + ac * s, ri + ar * s), n(ci + bc * s, ri + br * s)), (Some(a), Some(b)) if a.dot(b) < limit));
            if turned && grid.get(c, r).is_some() {
                if let Some(m) = mask.get_mut(r * cols + c) {
                    *m = true;
                }
            }
        }
    }
    let mut out: Vec<Vec<[f64; 3]>> = Vec::new();
    for path in traced(mask, cols, rows, LEAST_CELLS, MOST_LINES) {
        let plan: Vec<[f64; 2]> = path.iter().map(|(c, r)| grid.centre(*c, *r)).collect();
        let kept = super::contour::simplify(&plan, grid.cell * 0.25);
        let line: Vec<[f64; 3]> = kept.iter().filter_map(|p| grid.at(p[0], p[1]).map(|z| [p[0], p[1], f64::from(z)])).collect();
        if line.len() >= 2 {
            out.push(line);
        }
    }
    out
}

/// A mask of cells thinned to lines one cell wide and followed, from their
/// ends first, then round rings: each line its cells in order, at least
/// `least` of them, at most `most` lines.
pub(crate) fn traced(mut mask: Vec<bool>, cols: usize, rows: usize, least: usize, most: usize) -> Vec<Vec<(usize, usize)>> {
    if mask.len() != cols.saturating_mul(rows) {
        return Vec::new();
    }
    thin(&mut mask, cols, rows);
    let on = |m: &[bool], c: i64, r: i64| c >= 0 && r >= 0 && (c as usize) < cols && (r as usize) < rows && m.get(r as usize * cols + c as usize).copied().unwrap_or(false);
    const AROUND: [(i64, i64); 8] = [(0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1), (-1, 0), (-1, 1)];
    let degree = |m: &[bool], c: i64, r: i64| AROUND.iter().filter(|(dc, dr)| on(m, c + dc, r + dr)).count();
    let mut left = mask.clone();
    let mut starts: Vec<(i64, i64)> = Vec::new();
    for r in 0..rows as i64 {
        for c in 0..cols as i64 {
            if on(&mask, c, r) && degree(&mask, c, r) == 1 {
                starts.push((c, r));
            }
        }
    }
    for r in 0..rows as i64 {
        for c in 0..cols as i64 {
            if on(&mask, c, r) {
                starts.push((c, r));
            }
        }
    }
    let mut out: Vec<Vec<(usize, usize)>> = Vec::new();
    for (c0, r0) in starts {
        if !on(&left, c0, r0) || out.len() >= most {
            continue;
        }
        let mut path = vec![(c0, r0)];
        if let Some(m) = left.get_mut(r0 as usize * cols + c0 as usize) {
            *m = false;
        }
        let (mut c, mut r) = (c0, r0);
        while let Some((dc, dr)) = AROUND.iter().find(|(dc, dr)| on(&left, c + dc, r + dr)).copied() {
            c += dc;
            r += dr;
            if let Some(m) = left.get_mut(r as usize * cols + c as usize) {
                *m = false;
            }
            path.push((c, r));
        }
        if path.len() >= least {
            out.push(path.into_iter().map(|(c, r)| (c as usize, r as usize)).collect());
        }
    }
    out
}
