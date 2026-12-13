//! Denoising: statistical outlier removal. Each point's mean distance to its
//! k nearest neighbours is measured, a tile of the plan at a time (with a
//! margin, so neighbours across a tile's edge count); points whose mean is
//! far past the cloud's usual one, or with fewer than two neighbours within
//! the radius, become low noise (class 7).

use super::{Cloud, Near, Outcome};
use glam::DVec3;

/// Tiles are this wide in plan, in metres.
const TILE: f64 = 25.0;
/// The usual mean distance is measured on at most this many tiles.
const SAMPLE_TILES: usize = 16;

/// The points of one tile and its margin: where each is, and which are the tile's own.
struct Tile {
    world: Vec<DVec3>,
    /// Part and place of each point.
    at: Vec<(u32, u32)>,
    /// Whether the point is the tile's own, not its margin's.
    own: Vec<bool>,
    class: Vec<u8>,
}

fn gather(cloud: &dyn Cloud, lo: [f64; 2], hi: [f64; 2], margin: f64) -> Tile {
    let (glo, ghi) = ([lo[0] - margin, lo[1] - margin, f64::MIN], [hi[0] + margin, hi[1] + margin, f64::MAX]);
    let mut t = Tile { world: Vec::new(), at: Vec::new(), own: Vec::new(), class: Vec::new() };
    cloud.each_in(glo, ghi, &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if w[0] < glo[0] || w[1] < glo[1] || w[0] >= ghi[0] || w[1] >= ghi[1] || !w.iter().all(|v| v.is_finite()) {
                continue;
            }
            t.world.push(DVec3::from(*w));
            t.at.push((c.node, i as u32));
            t.own.push(w[0] >= lo[0] && w[1] >= lo[1] && w[0] < hi[0] && w[1] < hi[1]);
            t.class.push(c.class.get(i).copied().unwrap_or(0));
        }
        true
    });
    t
}

/// Each of a tile's own points: its mean distance to its k nearest, and how
/// many neighbours lie within the radius.
fn measure(t: &Tile, k: usize, radius: f64) -> Vec<(usize, f64, usize)> {
    let near = Near::build(&t.world, radius.max(0.25));
    (0..t.world.len())
        .filter(|i| t.own.get(*i).copied().unwrap_or(false))
        .map(|i| {
            let p = t.world[i];
            let found = near.nearest(p, k + 1);
            let others: Vec<f64> = found.iter().filter(|(j, _)| *j != i).map(|(_, d)| *d).take(k).collect();
            let mean = if others.is_empty() { f64::INFINITY } else { others.iter().sum::<f64>() / others.len() as f64 };
            let close = near.within(p, radius).len().saturating_sub(1);
            (i, mean, close)
        })
        .collect()
}

pub fn denoise(cloud: &dyn Cloud, k: usize, sigma: f64, radius: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let k = k.clamp(1, 64);
    let sigma = if sigma.is_finite() { sigma.clamp(0.5, 10.0) } else { 2.5 };
    let radius = if radius.is_finite() { radius.clamp(0.05, 50.0) } else { 1.0 };
    let Some((lo, hi)) = cloud.bounds() else {
        return Ok(Outcome { message: "The cloud has no points.".into(), ..Outcome::default() });
    };
    let margin = (radius * 2.0).max(2.0);
    let cols = (((hi[0] - lo[0]) / TILE).ceil() as usize).clamp(1, 4096);
    let rows = (((hi[1] - lo[1]) / TILE).ceil() as usize).clamp(1, 4096);
    let tile = |c: usize, r: usize| -> ([f64; 2], [f64; 2]) {
        let x0 = lo[0] + c as f64 * TILE;
        let y0 = lo[1] + r as f64 * TILE;
        // The last tile reaches past the far edge, so its points are its own.
        let x1 = if c + 1 == cols { hi[0] + 1.0 } else { x0 + TILE };
        let y1 = if r + 1 == rows { hi[1] + 1.0 } else { y0 + TILE };
        ([x0, y0], [x1, y1])
    };
    let all: Vec<(usize, usize)> = (0..rows).flat_map(|r| (0..cols).map(move |c| (c, r))).collect();

    // The usual mean distance and its spread, from tiles spread over the cloud.
    let step = (all.len() / SAMPLE_TILES).max(1);
    let (mut n, mut mean, mut m2) = (0f64, 0f64, 0f64);
    for &(c, r) in all.iter().step_by(step) {
        let (a, b) = tile(c, r);
        for (_, d, _) in measure(&gather(cloud, a, b, margin), k, radius) {
            if d.is_finite() {
                n += 1.0;
                let delta = d - mean;
                mean += delta / n;
                m2 += delta * (d - mean);
            }
        }
    }
    if n == 0.0 {
        return Ok(Outcome { message: "No points have neighbours to measure against.".into(), ..Outcome::default() });
    }
    let spread = (m2 / n).sqrt();
    // A surface's edge is farther from its neighbours than its middle: noise
    // is at least twice the usual distance as well as past the spread.
    let limit = (mean + sigma * spread).max(2.0 * mean);

    let mut classes = Vec::new();
    for (done, &(c, r)) in all.iter().enumerate() {
        let (a, b) = tile(c, r);
        let t = gather(cloud, a, b, margin);
        for (i, d, close) in measure(&t, k, radius) {
            let class = t.class.get(i).copied().unwrap_or(0);
            if (d > limit || close < 2) && class != 7 {
                if let Some(&(node, at)) = t.at.get(i) {
                    classes.push((node, at, 7u8));
                }
            }
        }
        progress((done + 1) as f32 / all.len() as f32);
    }
    let message = match classes.len() {
        0 => "No points are noise.".to_string(),
        1 => "1 point is noise now (class 7).".to_string(),
        count => format!("{count} points are noise now (class 7)."),
    };
    Ok(Outcome { message, classes, ..Outcome::default() })
}
