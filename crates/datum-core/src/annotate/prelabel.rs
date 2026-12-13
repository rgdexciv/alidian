//! Proposals from the shape of the cloud: the ground found, what stands on
//! it gathered into clusters, a box fitted to each, and a label guessed from
//! its size. Proposals are only proposals: nothing is drawn until accepted.
//! A trained model can take this one's place behind the `Proposer` trait.

use super::{Geometry, Taxonomy};
use crate::draw::Shape;
use glam::{DVec2, DVec3};
use std::collections::{HashMap, VecDeque};

/// Something the cloud suggests could be labelled.
#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    /// The label guessed, if any fits.
    pub class: Option<String>,
    pub shape: Shape,
    /// How sure the proposer is, 0 to 1.
    pub score: f64,
}

pub trait Proposer {
    /// What the proposer is called where proposals are listed.
    fn name(&self) -> &str;
    fn propose(&self, points: &[DVec3], taxonomy: &Taxonomy) -> Vec<Proposal>;
}

/// Proposals from geometry alone.
#[derive(Clone, Debug)]
pub struct GeometricProposer {
    /// Ground is the lowest point per cell this wide, in metres.
    pub cell: f64,
    /// Points this far above the ground stand on it.
    pub above_ground: f64,
    /// Points in touching cubes this wide belong to one cluster.
    pub voxel: f64,
    pub least_points: usize,
    pub least_height: f64,
}

impl Default for GeometricProposer {
    fn default() -> GeometricProposer {
        GeometricProposer { cell: 1.0, above_ground: 0.25, voxel: 0.5, least_points: 30, least_height: 0.3 }
    }
}

/// The value at a share (0..1) of a list, sorted in place.
fn share(values: &mut [f64], at: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    let i = ((values.len().saturating_sub(1)) as f64 * at).round() as usize;
    values.get(i).copied().unwrap_or(0.0)
}

impl GeometricProposer {
    /// The ground height under each place: the lowest point of its cell,
    /// unless that is well above the lowest of the cells round it (a cell
    /// wholly under a roof), when the lowest round it is taken.
    fn ground(&self, points: &[DVec3]) -> impl Fn(DVec2) -> f64 {
        let cell = self.cell;
        let key = move |p: DVec2| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64);
        let mut lowest: HashMap<(i64, i64), f64> = HashMap::new();
        for p in points {
            let z = lowest.entry(key(p.truncate())).or_insert(f64::INFINITY);
            *z = z.min(p.z);
        }
        let mut ground: HashMap<(i64, i64), f64> = HashMap::with_capacity(lowest.len());
        for (&(i, j), &z) in &lowest {
            let around = (-2..=2).flat_map(|a| (-2..=2).map(move |b| (i + a, j + b))).filter_map(|k| lowest.get(&k)).fold(f64::INFINITY, |m, &v| m.min(v));
            ground.insert((i, j), if z - around > 0.6 { around } else { z });
        }
        move |p: DVec2| ground.get(&key(p)).copied().unwrap_or(f64::NEG_INFINITY)
    }

    /// Points in touching cubes, gathered.
    fn clusters(&self, points: &[DVec3]) -> Vec<Vec<DVec3>> {
        let v = self.voxel;
        let key = |p: &DVec3| ((p.x / v).floor() as i64, (p.y / v).floor() as i64, (p.z / v).floor() as i64);
        let mut cubes: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        for (i, p) in points.iter().enumerate() {
            cubes.entry(key(p)).or_default().push(i);
        }
        let mut seen: HashMap<(i64, i64, i64), bool> = cubes.keys().map(|k| (*k, false)).collect();
        let mut out = Vec::new();
        let keys: Vec<(i64, i64, i64)> = cubes.keys().copied().collect();
        for start in keys {
            if seen.get(&start).copied().unwrap_or(true) {
                continue;
            }
            seen.insert(start, true);
            let mut queue = VecDeque::from([start]);
            let mut members = Vec::new();
            while let Some((x, y, z)) = queue.pop_front() {
                members.extend(cubes.get(&(x, y, z)).into_iter().flatten().filter_map(|&i| points.get(i).copied()));
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        for dz in -1..=1 {
                            let n = (x + dx, y + dy, z + dz);
                            if seen.get(&n) == Some(&false) {
                                seen.insert(n, true);
                                queue.push_back(n);
                            }
                        }
                    }
                }
            }
            out.push(members);
        }
        out
    }

    /// The upright box that fits a cluster: heading along its main axis in
    /// plan, sides at its 2nd and 98th percentiles, standing on the ground.
    fn fit(&self, cluster: &[DVec3], ground: &dyn Fn(DVec2) -> f64) -> Option<([f64; 3], [f64; 3], f64)> {
        let n = cluster.len() as f64;
        let mean = cluster.iter().fold(DVec2::ZERO, |s, p| s + p.truncate()) / n;
        let (mut cxx, mut cxy, mut cyy) = (0.0, 0.0, 0.0);
        for p in cluster {
            let d = p.truncate() - mean;
            cxx += d.x * d.x;
            cxy += d.x * d.y;
            cyy += d.y * d.y;
        }
        let mut yaw = 0.5 * (2.0 * cxy).atan2(cxx - cyy);
        let (s, c) = yaw.sin_cos();
        let mut along: Vec<f64> = cluster.iter().map(|p| (p.x - mean.x) * c + (p.y - mean.y) * s).collect();
        let mut across: Vec<f64> = cluster.iter().map(|p| -(p.x - mean.x) * s + (p.y - mean.y) * c).collect();
        let (u0, u1) = (share(&mut along, 0.02), share(&mut along, 0.98));
        let (v0, v1) = (share(&mut across, 0.02), share(&mut across, 0.98));
        let (um, vm) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
        let middle = mean + DVec2::new(um * c - vm * s, um * s + vm * c);
        let (mut length, mut width) = (u1 - u0, v1 - v0);
        if width > length {
            std::mem::swap(&mut length, &mut width);
            yaw += std::f64::consts::FRAC_PI_2;
        }
        let floor = ground(middle);
        let mut heights: Vec<f64> = cluster.iter().map(|p| p.z).collect();
        let top = share(&mut heights, 0.98);
        let height = top - floor;
        if !(floor.is_finite() && height >= self.least_height && length > 0.0 && width > 0.0) {
            return None;
        }
        // Headings are kept in [0, 180) degrees: a box looks the same from either end.
        let yaw = yaw.rem_euclid(std::f64::consts::PI);
        Some(([middle.x, middle.y, floor + height / 2.0], [length, width.max(0.05), height], yaw))
    }
}

/// The box label whose size range holds a box. When several do, the most
/// particular one (the smallest range) is taken, then the one whose middle
/// is nearest: a person-sized box is a pedestrian before it is a sign.
pub fn class_for(size: [f64; 3], taxonomy: &Taxonomy) -> Option<String> {
    taxonomy
        .classes
        .iter()
        .filter(|c| c.geometry == Geometry::Box)
        .filter_map(|c| {
            let range = c.size?;
            let fits = (0..3).all(|k| size[k] >= range[k][0] && size[k] <= range[k][1]);
            let spread: f64 = (0..3).map(|k| (range[k][1] - range[k][0]).max(1e-3)).product();
            let off: f64 = (0..3).map(|k| (size[k] - (range[k][0] + range[k][1]) / 2.0).powi(2)).sum();
            fits.then_some((spread, off, c.id.clone()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)))
        .map(|(_, _, id)| id)
}

impl Proposer for GeometricProposer {
    fn name(&self) -> &str {
        "Shape of the cloud"
    }

    fn propose(&self, points: &[DVec3], taxonomy: &Taxonomy) -> Vec<Proposal> {
        let points: Vec<DVec3> = points.iter().copied().filter(|p| p.is_finite()).collect();
        if points.len() < self.least_points {
            return Vec::new();
        }
        let ground = self.ground(&points);
        let standing: Vec<DVec3> = points.iter().copied().filter(|p| p.z - ground(p.truncate()) > self.above_ground).collect();
        let mut out: Vec<Proposal> = self
            .clusters(&standing)
            .into_iter()
            .filter(|c| c.len() >= self.least_points)
            .filter_map(|c| {
                let (center, size, yaw) = self.fit(&c, &ground)?;
                let class = class_for(size, taxonomy);
                let score = if class.is_some() { 0.7 } else { 0.4 };
                Some(Proposal { class, shape: Shape::Cuboid { center, size, yaw }, score })
            })
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }
}
