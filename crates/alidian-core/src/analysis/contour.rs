//! Contours by marching squares over a grid's cell middles: each square of
//! four known cells gives the level's crossing of its sides (a saddle split
//! by the square's mean), the pieces are chained into lines (rings kept
//! closed) and simplified to a quarter of a cell. No line crosses a hole.

use super::Grid;
use std::collections::HashMap;

/// The most contour lines, and points in them all, one run may make.
pub const MOST_LINES: usize = 5_000;
pub const MOST_POINTS: usize = 500_000;

/// One contour line: its height, whether it is a major one, its points
/// (the first repeated at the end when the line is a ring).
#[derive(Clone, Debug, PartialEq)]
pub struct Contour {
    pub z: f64,
    pub major: bool,
    pub closed: bool,
    pub points: Vec<[f64; 3]>,
}

/// A side of a square, by the cell it starts at and its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Side {
    /// From (c, r) to (c + 1, r).
    Across(usize, usize),
    /// From (c, r) to (c, r + 1).
    Up(usize, usize),
}

/// Where a level crosses a side, by linear interpolation.
fn cross(grid: &Grid, side: Side, level: f64) -> Option<[f64; 2]> {
    let ((c0, r0), (c1, r1)) = match side {
        Side::Across(c, r) => ((c, r), (c + 1, r)),
        Side::Up(c, r) => ((c, r), (c, r + 1)),
    };
    let (a, b) = (f64::from(grid.get(c0, r0)?), f64::from(grid.get(c1, r1)?));
    let t = if (b - a).abs() > 1e-12 { ((level - a) / (b - a)).clamp(0.0, 1.0) } else { 0.5 };
    let (p, q) = (grid.centre(c0, r0), grid.centre(c1, r1));
    Some([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t])
}

/// The pieces a level makes in one square, as pairs of sides.
fn pieces(v: [f64; 4], level: f64, c: usize, r: usize) -> Vec<(Side, Side)> {
    // Corners: 0 (c, r), 1 (c + 1, r), 2 (c + 1, r + 1), 3 (c, r + 1).
    let (s, e, n, w) = (Side::Across(c, r), Side::Up(c + 1, r), Side::Across(c, r + 1), Side::Up(c, r));
    let case = v.iter().enumerate().fold(0u8, |acc, (i, x)| if *x > level { acc | (1 << i) } else { acc });
    match case {
        0 | 15 => vec![],
        1 | 14 => vec![(w, s)],
        2 | 13 => vec![(s, e)],
        3 | 12 => vec![(w, e)],
        4 | 11 => vec![(e, n)],
        6 | 9 => vec![(s, n)],
        7 | 8 => vec![(w, n)],
        5 | 10 => {
            // A saddle: the square's mean says which corners join.
            let high_middle = v.iter().sum::<f64>() / 4.0 > level;
            let joined = (case == 5) == high_middle;
            if joined {
                vec![(w, n), (s, e)]
            } else {
                vec![(w, s), (e, n)]
            }
        }
        _ => vec![],
    }
}

/// Keep the points of a line that matter to within `tolerance` in plan
/// (Douglas–Peucker, without recursion).
pub(crate) fn simplify(points: &[[f64; 2]], tolerance: f64) -> Vec<[f64; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut stack = vec![(0usize, points.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let (a, b) = (points[i], points[j]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let (mut far, mut at) = (0.0f64, i);
        for (k, p) in points.iter().enumerate().take(j).skip(i + 1) {
            let d = if len > 1e-12 { ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / len } else { ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt() };
            if d > far {
                far = d;
                at = k;
            }
        }
        if far > tolerance {
            keep[at] = true;
            stack.push((i, at));
            stack.push((at, j));
        }
    }
    points.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect()
}

/// The contours of a grid every `minor` metres, every `major` metres marked
/// as major. Refused when the intervals would make too many lines.
pub fn contours(grid: &Grid, minor: f64, major: f64) -> Result<Vec<Contour>, String> {
    if !(minor.is_finite() && minor > 0.0) {
        return Err("The contour interval must be above zero.".into());
    }
    let major = if major.is_finite() && major >= minor { major } else { minor * 5.0 };
    let st = grid.stats();
    if st.cells == 0 {
        return Err("The grid has no known cells.".into());
    }
    let first = (st.min / minor).ceil() as i64;
    let last = (st.max / minor).floor() as i64;
    let levels = (last - first + 1).max(0) as usize;
    if levels > MOST_LINES {
        return Err(format!("A {minor} m interval over heights from {:.2} to {:.2} m gives {levels} levels: use a wider interval.", st.min, st.max));
    }
    // One pass over the squares: each gives the pieces of the levels it
    // spans, and the run is refused as soon as the pieces pass the bound.
    let mut levels_found: std::collections::BTreeMap<i64, Vec<(Side, Side)>> = std::collections::BTreeMap::new();
    let mut pieces_made = 0usize;
    for r in 0..grid.rows.saturating_sub(1) {
        for c in 0..grid.cols.saturating_sub(1) {
            let (Some(a), Some(b), Some(d), Some(e)) = (grid.get(c, r), grid.get(c + 1, r), grid.get(c + 1, r + 1), grid.get(c, r + 1)) else {
                continue;
            };
            let v = [f64::from(a), f64::from(b), f64::from(d), f64::from(e)];
            let (lo, hi) = v.iter().fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(*x), hi.max(*x)));
            // Levels at or above the lowest corner and below the highest cross the square.
            let (k0, k1) = ((lo / minor).ceil() as i64, (hi / minor).ceil() as i64 - 1);
            for k in k0.max(first)..=k1.min(last) {
                for piece in pieces(v, k as f64 * minor, c, r) {
                    pieces_made += 1;
                    if pieces_made > MOST_POINTS {
                        return Err(format!("These intervals would make more than {MOST_POINTS} contour points: use a wider interval, or a coarser grid."));
                    }
                    levels_found.entry(k).or_default().push(piece);
                }
            }
        }
    }
    let mut out: Vec<Contour> = Vec::new();
    let mut total = 0usize;
    for (k, segs) in levels_found {
        let level = k as f64 * minor;
        // Each side crossed, with the pieces that meet there.
        let mut ends: HashMap<Side, Vec<usize>> = HashMap::with_capacity(segs.len() * 2);
        for (i, piece) in segs.iter().enumerate() {
            ends.entry(piece.0).or_default().push(i);
            ends.entry(piece.1).or_default().push(i);
        }
        // Chain the pieces: open lines from their loose ends first, then rings.
        let mut used = vec![false; segs.len()];
        let mut starts: Vec<usize> = (0..segs.len()).filter(|&i| [segs[i].0, segs[i].1].iter().any(|s| ends.get(s).is_some_and(|l| l.len() == 1))).collect();
        starts.extend(0..segs.len());
        for start in starts {
            if used[start] {
                continue;
            }
            let (a, b) = segs[start];
            // Begin at the loose end, if there is one.
            let (mut at, mut line) = if ends.get(&b).is_some_and(|l| l.len() == 1) { (a, vec![b, a]) } else { (b, vec![a, b]) };
            used[start] = true;
            loop {
                let next = ends.get(&at).and_then(|l| l.iter().copied().find(|i| !used[*i]));
                let Some(i) = next else {
                    break;
                };
                used[i] = true;
                let (p, q) = segs[i];
                at = if p == at { q } else { p };
                line.push(at);
            }
            let closed = line.len() > 2 && line.first() == line.last();
            let plan: Vec<[f64; 2]> = line.iter().filter_map(|s| cross(grid, *s, level)).collect();
            let mut kept = simplify(&plan, grid.cell * 0.25);
            if closed && kept.len() < 4 {
                kept = plan.clone();
            }
            if kept.len() < 2 {
                continue;
            }
            total += kept.len();
            if out.len() >= MOST_LINES || total > MOST_POINTS {
                return Err(format!("These intervals would make more than {MOST_LINES} contour lines: use a wider interval."));
            }
            let is_major = ((level / major).round() * major - level).abs() < minor * 1e-6;
            out.push(Contour { z: level, major: is_major, closed, points: kept.iter().map(|p| [p[0], p[1], level]).collect() });
        }
    }
    Ok(out)
}
