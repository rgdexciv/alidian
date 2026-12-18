//! Denoising: statistical outlier removal. Each point's mean distance to its
//! k nearest neighbours is measured, a tile of the plan at a time (with a
//! margin, so neighbours across a tile's edge count); points whose mean is
//! far past the cloud's usual one, or with fewer than two neighbours within
//! the radius, become low noise (class 7).

use super::{gather, Cloud, Near, Outcome, Tile};

use super::TILE;
/// The usual mean distance is measured on at most this many tiles.
const SAMPLE_TILES: usize = 16;

/// Each of a tile's own points: its mean distance to its k nearest, and how
/// many neighbours (up to two) lie within the radius.
fn measure(t: &Tile, k: usize, radius: f64, margin: f64) -> Vec<(usize, f64, usize)> {
    // Voxels that hold about k points, whatever the cloud's density.
    let cell = Near::cell_for(t.world.len(), (TILE + 2.0 * margin).powi(2), k, 0.02, radius.max(0.25));
    let near = Near::build(&t.world, cell);
    (0..t.world.len())
        .filter(|i| t.own.get(*i).copied().unwrap_or(false))
        .map(|i| {
            let p = t.world[i];
            let found = near.nearest(p, k + 1);
            let others: Vec<f64> = found.iter().filter(|(j, _)| *j != i).map(|(_, d)| *d).take(k).collect();
            let mean = if others.is_empty() { f64::INFINITY } else { others.iter().sum::<f64>() / others.len() as f64 };
            let close = near.count_within(p, radius, 3).saturating_sub(1);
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
    let _ = (lo, hi);
    let margin = (radius * 2.0).max(2.0);
    // Only tiles that hold points: a stray point far away adds one tile.
    let all = super::occupied_tiles(cloud);

    // The usual mean distance and its spread, from tiles spread over the cloud.
    let step = (all.len() / SAMPLE_TILES).max(1);
    let (mut n, mut mean, mut m2) = (0f64, 0f64, 0f64);
    for &(a, b) in all.iter().step_by(step) {
        for (_, d, _) in measure(&gather(cloud, a, b, margin), k, radius, margin) {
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
    // A point is alone when it has no two neighbours within the radius, or
    // within a few times the cloud's usual spacing where the cloud is sparse.
    let lone = radius.max(2.5 * mean);

    let mut changes = super::ClassChanges::default();
    let mut shown = 0.0f32;
    for (done, &(a, b)) in all.iter().enumerate() {
        let t = gather(cloud, a, b, margin.max(lone * 2.0));
        for (i, d, close) in measure(&t, k, lone, margin) {
            let class = t.class.get(i).copied().unwrap_or(0);
            if (d > limit || close < 2) && class != 7 {
                if let Some(&(node, at)) = t.at.get(i) {
                    changes.push(node, at, 7u8);
                }
            }
        }
        let now = (done + 1) as f32 / all.len().max(1) as f32;
        if now - shown >= 0.01 || done + 1 == all.len() {
            shown = now;
            progress(now);
        }
    }
    changes.shrink();
    let message = match changes.len() {
        0 => "No points are noise.".to_string(),
        1 => "1 point is noise now (class 7).".to_string(),
        count => format!("{count} points are noise now (class 7)."),
    };
    Ok(Outcome { message, changes, ..Outcome::default() })
}
