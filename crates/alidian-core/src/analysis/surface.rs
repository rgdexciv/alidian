//! A grid as a surface in the 3D view: a vertex at the middle of each cell
//! (or of each block of cells, when the grid is too big to show whole),
//! coloured by height with the colour ramp and lit from the north-west, two
//! triangles a square of four known vertices, none across a hole.

use super::Grid;
use glam::DVec3;

/// What the renderer draws: positions relative to `base` (world), a colour
/// for each, and triangles as triples of positions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub base: [f64; 3],
    pub pos: Vec<[f32; 3]>,
    pub rgba: Vec<[u8; 4]>,
    pub index: Vec<u32>,
}

/// The mesh of a grid, at most `most_side` vertices along either side.
pub fn mesh(grid: &Grid, ramp: &[[u8; 4]; 256], most_side: usize) -> Mesh {
    mesh_over(grid, None, ramp, most_side)
}

/// The mesh of a surface of heights, coloured by its heights or, given
/// `colour` (a grid of the same size: slope, flow, depth), by that grid's
/// values: grey where those are unknown.
pub fn mesh_over(grid: &Grid, colour: Option<&Grid>, ramp: &[[u8; 4]; 256], most_side: usize) -> Mesh {
    let colour = colour.filter(|c| c.cols == grid.cols && c.rows == grid.rows);
    let most_side = most_side.clamp(2, 2048);
    let block = grid.cols.max(grid.rows).div_ceil(most_side).max(1);
    let (vc, vr) = (grid.cols.div_ceil(block), grid.rows.div_ceil(block));
    // Each block's mean height and the middle of the cells it holds.
    let mut heights = vec![f32::NAN; vc * vr];
    let mut tints = vec![f32::NAN; if colour.is_some() { vc * vr } else { 0 }];
    let mut places = vec![[0.0f64; 2]; vc * vr];
    for br in 0..vr {
        for bc in 0..vc {
            let (mut sum, mut n, mut tint, mut tinted) = (0.0f64, 0u32, 0.0f64, 0u32);
            let (c0, r0) = (bc * block, br * block);
            let (c1, r1) = ((c0 + block).min(grid.cols), (r0 + block).min(grid.rows));
            for r in r0..r1 {
                for c in c0..c1 {
                    if let Some(v) = grid.get(c, r) {
                        sum += f64::from(v);
                        n += 1;
                    }
                    if let Some(v) = colour.and_then(|g| g.get(c, r)) {
                        tint += f64::from(v);
                        tinted += 1;
                    }
                }
            }
            let k = br * vc + bc;
            if let Some(t) = tints.get_mut(k).filter(|_| tinted > 0) {
                *t = (tint / f64::from(tinted)) as f32;
            }
            let a = grid.centre(c0, r0);
            let b = grid.centre(c1.saturating_sub(1), r1.saturating_sub(1));
            if let (Some(h), Some(p)) = (heights.get_mut(k), places.get_mut(k)) {
                *p = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                if n > 0 {
                    *h = (sum / f64::from(n)) as f32;
                }
            }
        }
    }
    let stats = heights.iter().filter(|h| !h.is_nan()).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), h| (lo.min(*h), hi.max(*h)));
    if stats.0 > stats.1 {
        return Mesh::default();
    }
    let base = [grid.origin[0], grid.origin[1], f64::from(stats.0)];
    // The colours are spread over the colouring grid's values, or the heights.
    let range = if colour.is_some() { tints.iter().filter(|t| !t.is_nan()).fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), t| (lo.min(*t), hi.max(*t))) } else { stats };
    let span = (range.1 - range.0).max(1e-6);
    let h = |c: usize, r: usize| heights.get(r * vc + c).copied().filter(|v| !v.is_nan());
    let step = block as f64 * grid.cell;
    let light = DVec3::new(-1.0, 1.0, 2.0).normalize();
    let mut out = Mesh { base, ..Mesh::default() };
    let mut slot = vec![u32::MAX; vc * vr];
    for r in 0..vr {
        for c in 0..vc {
            let Some(z) = h(c, r) else {
                continue;
            };
            // The slope from the neighbours, for light and shade.
            let side = |dc: i64, dr: i64| -> Option<f32> {
                let (cc, rr) = (c as i64 + dc, r as i64 + dr);
                (cc >= 0 && rr >= 0 && (cc as usize) < vc && (rr as usize) < vr).then(|| h(cc as usize, rr as usize)).flatten()
            };
            let dzdx = match (side(-1, 0), side(1, 0)) {
                (Some(a), Some(b)) => f64::from(b - a) / (2.0 * step),
                (None, Some(b)) => f64::from(b - z) / step,
                (Some(a), None) => f64::from(z - a) / step,
                _ => 0.0,
            };
            let dzdy = match (side(0, -1), side(0, 1)) {
                (Some(a), Some(b)) => f64::from(b - a) / (2.0 * step),
                (None, Some(b)) => f64::from(b - z) / step,
                (Some(a), None) => f64::from(z - a) / step,
                _ => 0.0,
            };
            let normal = DVec3::new(-dzdx, -dzdy, 1.0).normalize();
            let shade = 0.55 + 0.45 * normal.dot(light).max(0.0);
            let value = if colour.is_some() { tints.get(r * vc + c).copied().unwrap_or(f32::NAN) } else { z };
            let [cr, cg, cb, _] = if value.is_nan() {
                [150, 152, 156, 255]
            } else {
                let t = ((value - range.0) / span).clamp(0.0, 1.0);
                ramp.get((t * 255.0).round() as usize).copied().unwrap_or([200, 200, 200, 255])
            };
            let lit = |v: u8| (f64::from(v) * shade).round().clamp(0.0, 255.0) as u8;
            let place = places.get(r * vc + c).copied().unwrap_or([0.0; 2]);
            if let Some(s) = slot.get_mut(r * vc + c) {
                *s = out.pos.len() as u32;
            }
            out.pos.push([(place[0] - base[0]) as f32, (place[1] - base[1]) as f32, z - stats.0]);
            out.rgba.push([lit(cr), lit(cg), lit(cb), 255]);
        }
    }
    let at = |c: usize, r: usize| slot.get(r * vc + c).copied().filter(|s| *s != u32::MAX);
    for r in 0..vr.saturating_sub(1) {
        for c in 0..vc.saturating_sub(1) {
            if let (Some(a), Some(b), Some(d), Some(e)) = (at(c, r), at(c + 1, r), at(c, r + 1), at(c + 1, r + 1)) {
                out.index.extend([a, b, e, a, e, d]);
            }
        }
    }
    out
}
