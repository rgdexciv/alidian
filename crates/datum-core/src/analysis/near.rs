//! Neighbours among points: a hash of voxels, for the points within a radius
//! of a place and the nearest few, without comparing every pair.

use glam::DVec3;
use std::collections::HashMap;

pub struct Near {
    cell: f64,
    voxels: HashMap<(i64, i64, i64), Vec<u32>>,
    points: Vec<DVec3>,
    /// The largest distance a search needs to grow to.
    extent: f64,
}

impl Near {
    /// An index over `points`, in voxels of side `cell` (the distance most
    /// searches look within).
    pub fn build(points: &[DVec3], cell: f64) -> Near {
        let cell = if cell.is_finite() && cell > 0.0 { cell } else { 1.0 };
        let mut voxels: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
        let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
        let mut kept = Vec::with_capacity(points.len());
        for p in points.iter().filter(|p| p.is_finite()).take(u32::MAX as usize) {
            voxels.entry(Self::key(*p, cell)).or_default().push(kept.len() as u32);
            lo = lo.min(*p);
            hi = hi.max(*p);
            kept.push(*p);
        }
        let extent = if kept.is_empty() { 0.0 } else { (hi - lo).length() + cell };
        Near { cell, voxels, points: kept, extent }
    }

    fn key(p: DVec3, cell: f64) -> (i64, i64, i64) {
        ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64)
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    pub fn point(&self, i: usize) -> Option<DVec3> {
        self.points.get(i).copied()
    }

    /// Each point within `r` of `p`, with its distance squared.
    fn around(&self, p: DVec3, r: f64, mut each: impl FnMut(usize, f64)) {
        if !(p.is_finite() && r.is_finite() && r >= 0.0) {
            return;
        }
        let reach = ((r / self.cell).ceil() as i64).clamp(0, 1 << 20);
        let (cx, cy, cz) = Self::key(p, self.cell);
        // Few voxels to look in: walk them; many: walk the voxels that exist.
        let span = (2 * reach + 1) as f64;
        if span * span * span <= self.voxels.len() as f64 * 4.0 {
            for x in cx - reach..=cx + reach {
                for y in cy - reach..=cy + reach {
                    for z in cz - reach..=cz + reach {
                        for &i in self.voxels.get(&(x, y, z)).into_iter().flatten() {
                            if let Some(q) = self.points.get(i as usize) {
                                let d = (*q - p).length_squared();
                                if d <= r * r {
                                    each(i as usize, d);
                                }
                            }
                        }
                    }
                }
            }
        } else {
            for (k, list) in &self.voxels {
                if (k.0 - cx).abs() > reach || (k.1 - cy).abs() > reach || (k.2 - cz).abs() > reach {
                    continue;
                }
                for &i in list {
                    if let Some(q) = self.points.get(i as usize) {
                        let d = (*q - p).length_squared();
                        if d <= r * r {
                            each(i as usize, d);
                        }
                    }
                }
            }
        }
    }

    /// The points within `r` of `p`.
    pub fn within(&self, p: DVec3, r: f64) -> Vec<usize> {
        let mut out = Vec::new();
        self.around(p, r, |i, _| out.push(i));
        out.sort_unstable();
        out
    }

    /// The point nearest `p` within `most`, with its distance: the search
    /// grows from one voxel, so a near point is found quickly and a far one
    /// is not looked for past `most`.
    pub fn nearest_within(&self, p: DVec3, most: f64) -> Option<(usize, f64)> {
        if self.points.is_empty() || !p.is_finite() || !(most >= 0.0) || !most.is_finite() {
            return None;
        }
        let mut r = self.cell.min(most);
        loop {
            let mut best: Option<(usize, f64)> = None;
            self.around(p, r, |i, d| {
                if best.is_none_or(|(j, b)| d < b || (d == b && i < j)) {
                    best = Some((i, d));
                }
            });
            if let Some((i, d)) = best {
                return Some((i, d.sqrt()));
            }
            if r >= most {
                return None;
            }
            r = (r * 2.0).min(most);
        }
    }

    /// The `k` points nearest `p` with their distances, nearest first.
    pub fn nearest(&self, p: DVec3, k: usize) -> Vec<(usize, f64)> {
        if k == 0 || self.points.is_empty() || !p.is_finite() {
            return Vec::new();
        }
        let mut r = self.cell;
        loop {
            let mut found: Vec<(usize, f64)> = Vec::new();
            self.around(p, r, |i, d| found.push((i, d)));
            if found.len() >= k || r >= self.extent {
                found.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                found.truncate(k);
                return found.into_iter().map(|(i, d)| (i, d.sqrt())).collect();
            }
            r = (r * 2.0).min(self.extent.max(self.cell));
        }
    }
}
