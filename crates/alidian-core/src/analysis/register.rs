//! Registration: one cloud moved onto another by iterative closest points,
//! point to plane, on a voxel sample of each; and a cloud moved by building
//! its index again with every point moved, each keeping its place in its
//! source (so painted labels, which name points by that place, stay theirs).

use super::{Cloud, Near, Outcome, Table};
use crate::cloud::{Attrs, Points};
use crate::io::{IoError, PointSource, SourceInfo};
use crate::octree::{self, BuildOpts, Built, Octree};
use glam::{DMat3, DMat4, DVec3, DVec4};
use std::collections::HashMap;

/// A registration is refused when less of the moving cloud than this lies near the other.
const LEAST_OVERLAP: f64 = 0.10;
/// Each round keeps the nearest nine pairs in ten.
const KEEP: f64 = 0.9;
const MOST_ROUNDS: usize = 50;
/// A round that moves the cloud less than 1 mm and 0.001° ends the fit.
const STILL_SHIFT: f64 = 0.001;
const STILL_TURN: f64 = 0.001 * std::f64::consts::PI / 180.0;
/// A fixed point's surface is fitted to this many neighbours.
const NORMAL_NEIGHBOURS: usize = 8;
/// A neighbourhood whose thinnest spread is above this share of the whole is
/// not a surface (a corner, a bush): its pairs are left out.
const LEAST_FLAT: f64 = 0.08;
/// A direction the pairs hold with less than this share of the strongest
/// (turns counted by how far they move the points) is not held: noise in the
/// surfaces' directions alone gives about a ten-thousandth.
const LEAST_HOLD: f64 = 1e-3;
/// Fewer pairs than this hold no move.
const LEAST_PAIRS: usize = 12;
/// The moving cloud's sample the rounds work with.
const MOST_MOVING: usize = 50_000;
/// The most points a sample may have, and the other cloud's sample a registration takes.
pub const MOST_SAMPLE: usize = 200_000;

/// A voxel side that can be used: finite, from 1 cm to 100 m; 0.5 m otherwise.
fn sane_voxel(voxel: f64) -> f64 {
    if voxel.is_finite() && voxel > 0.0 {
        voxel.clamp(0.01, 100.0)
    } else {
        0.5
    }
}

fn key(p: DVec3, voxel: f64) -> (i64, i64, i64) {
    ((p.x / voxel).floor() as i64, (p.y / voxel).floor() as i64, (p.z / voxel).floor() as i64)
}

fn metres(v: f64) -> String {
    if v.abs() < 0.1 {
        format!("{:.1} mm", v * 1000.0)
    } else {
        format!("{v:.3} m")
    }
}

/// One point a voxel (the middle of the points in it), noise left out, and
/// at most `most` of them: when more voxels fill, the voxel doubles. Returns
/// the points in a fixed order and the voxel used.
pub fn sample(cloud: &dyn Cloud, voxel: f64, most: usize, progress: &mut dyn FnMut(f32)) -> (Vec<DVec3>, f64) {
    let mut voxel = sane_voxel(voxel);
    let most = most.clamp(100, 2_000_000);
    let total = cloud.count().max(1);
    let mut seen = 0u64;
    let mut cells: HashMap<(i64, i64, i64), (DVec3, u32)> = HashMap::new();
    cloud.each(&mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if matches!(c.class.get(i), Some(7 | 18)) {
                continue;
            }
            let p = DVec3::from_array(*w);
            if !p.is_finite() {
                continue;
            }
            let cell = cells.entry(key(p, voxel)).or_insert((DVec3::ZERO, 0));
            cell.0 += p;
            cell.1 = cell.1.saturating_add(1);
        }
        while cells.len() > most {
            voxel *= 2.0;
            let mut coarser: HashMap<(i64, i64, i64), (DVec3, u32)> = HashMap::with_capacity(cells.len() / 4);
            for (sum, n) in std::mem::take(&mut cells).into_values() {
                let at = coarser.entry(key(sum / f64::from(n.max(1)), voxel)).or_insert((DVec3::ZERO, 0));
                at.0 += sum;
                at.1 = at.1.saturating_add(n);
            }
            cells = coarser;
        }
        seen += c.world.len() as u64;
        progress((seen as f32 / total as f32).min(1.0));
        true
    });
    let mut kept: Vec<((i64, i64, i64), DVec3)> = cells.into_iter().map(|(k, (sum, n))| (k, sum / f64::from(n.max(1)))).collect();
    kept.sort_unstable_by_key(|(k, _)| *k);
    (kept.into_iter().map(|(_, p)| p).collect(), voxel)
}

/// The sample one cloud gives for another's registration, rounded to the millimetre.
pub fn sample_job(cloud: &dyn Cloud, voxel: f64, most: usize, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let (points, used) = sample(cloud, voxel, most.min(MOST_SAMPLE), progress);
    if points.is_empty() {
        return Err("The cloud has no points to sample.".into());
    }
    let mm = |v: f64| (v * 1000.0).round() / 1000.0;
    let points: Vec<[f64; 3]> = points.iter().map(|p| [mm(p.x), mm(p.y), mm(p.z)]).collect();
    Ok(Outcome { message: format!("Sampled {} points, one a {} voxel.", points.len(), metres(used)), points, ..Outcome::default() })
}

/// The direction a surface faces round `p`, from its nearest neighbours;
/// none where the points round it are not a surface.
fn normal_at(near: &Near, p: DVec3) -> Option<DVec3> {
    let found = near.nearest(p, NORMAL_NEIGHBOURS + 1);
    if found.len() < 4 {
        return None;
    }
    let pts: Vec<DVec3> = found.iter().filter_map(|(i, _)| near.point(*i)).collect();
    let mean = pts.iter().fold(DVec3::ZERO, |a, q| a + *q) / pts.len() as f64;
    let mut m = [[0.0f64; 3]; 3];
    for q in &pts {
        let d = (*q - mean).to_array();
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell += d[i] * d[j];
            }
        }
    }
    let e = super::classify::eigen_sym3(m);
    let sum = e[0] + e[1] + e[2];
    if !(sum > 0.0) || e[2].max(0.0) / sum > LEAST_FLAT {
        return None;
    }
    // The direction of the least spread: the rows of M − λI all lie across it.
    let a = DMat3::from_cols_array_2d(&m) - DMat3::from_diagonal(DVec3::splat(e[2]));
    let rows = [a.row(0), a.row(1), a.row(2)];
    let n = [rows[0].cross(rows[1]), rows[0].cross(rows[2]), rows[1].cross(rows[2])].into_iter().max_by(|x, y| x.length_squared().total_cmp(&y.length_squared()))?;
    (n.length_squared() > sum * sum * 1e-24).then(|| n.normalize()).filter(|n| n.is_finite())
}

/// The share of `points` with a point of `near` within `reach` (a sample of at most 4000).
fn share_within(near: &Near, points: &[DVec3], reach: f64) -> f64 {
    let step = (points.len() / 4000).max(1);
    let (mut asked, mut found) = (0usize, 0usize);
    for p in points.iter().step_by(step) {
        asked += 1;
        if near.nearest_within(*p, reach).is_some() {
            found += 1;
        }
    }
    found as f64 / asked.max(1) as f64
}

/// The pairs a round fits: each moving point at `t` with its nearest fixed
/// point and that point's surface; the nearest nine in ten, and of those,
/// once the fit has settled (`settled`), none far further off the surface
/// than is typical. Before it settles, pairs far off their surfaces are the
/// ones that see the move, so they are all kept.
fn pairs_of(near: &Near, normals: &[Option<DVec3>], moving: &[DVec3], t: DMat4, reach: f64, settled: bool) -> Vec<(DVec3, DVec3, DVec3)> {
    let mut found: Vec<(DVec3, DVec3, DVec3, f64)> = moving
        .iter()
        .filter_map(|p| {
            let pm = t.transform_point3(*p);
            let (j, d) = near.nearest_within(pm, reach)?;
            let n = normals.get(j).copied().flatten()?;
            Some((pm, near.point(j)?, n, d))
        })
        .collect();
    found.sort_by(|a, b| a.3.total_cmp(&b.3));
    found.truncate((found.len() as f64 * KEEP).ceil() as usize);
    if !settled {
        return found.into_iter().map(|(p, q, n, _)| (p, q, n)).collect();
    }
    let mut off: Vec<f64> = found.iter().map(|(p, q, n, _)| (*p - *q).dot(*n).abs()).collect();
    off.sort_by(f64::total_cmp);
    let limit = (off.get(off.len() / 2).copied().unwrap_or(0.0) * 3.0).max(0.001);
    found.into_iter().filter(|(p, q, n, _)| (*p - *q).dot(*n).abs() <= limit).map(|(p, q, n, _)| (p, q, n)).collect()
}

/// Solve A x = b for a symmetric A (by Cholesky); none when some direction
/// holds less than `LEAST_HOLD` of the strongest. Each pivot is what its
/// direction holds once the others are accounted for.
fn solve6(a: [[f64; 6]; 6], b: [f64; 6]) -> Option<[f64; 6]> {
    let strongest = (0..6).map(|i| a[i][i]).fold(0.0, f64::max);
    if !(strongest > 0.0 && strongest.is_finite()) {
        return None;
    }
    let mut l = [[0.0f64; 6]; 6];
    for i in 0..6 {
        for j in 0..=i {
            let mut s = a[i][j];
            for k in 0..j {
                s -= l[i][k] * l[j][k];
            }
            if i == j {
                if !(s >= strongest * LEAST_HOLD) {
                    return None;
                }
                l[i][i] = s.sqrt();
            } else {
                l[i][j] = s / l[j][j];
            }
        }
    }
    let mut y = [0.0f64; 6];
    for i in 0..6 {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i][k] * y[k];
        }
        y[i] = s / l[i][i];
    }
    let mut x = [0.0f64; 6];
    for i in (0..6).rev() {
        let mut s = y[i];
        for k in i + 1..6 {
            s -= l[k][i] * x[k];
        }
        x[i] = s / l[i][i];
    }
    x.iter().all(|v| v.is_finite()).then_some(x)
}

/// The small turn and shift that bring the pairs' points onto their
/// surfaces, to first order: (turn about x, y, z in radians; shift x, y, z).
/// Turns are weighed by how far they move the points, so a turn and a shift
/// are held alike.
fn step(pairs: &[(DVec3, DVec3, DVec3)]) -> Option<[f64; 6]> {
    let reach = (pairs.iter().map(|(p, _, _)| p.length_squared()).sum::<f64>() / pairs.len().max(1) as f64).sqrt().max(1e-3);
    let mut a = [[0.0f64; 6]; 6];
    let mut b = [0.0f64; 6];
    for (p, q, n) in pairs {
        let c = p.cross(*n) / reach;
        let j = [c.x, c.y, c.z, n.x, n.y, n.z];
        let r = (*p - *q).dot(*n);
        for (i, row) in a.iter_mut().enumerate() {
            for (k, cell) in row.iter_mut().enumerate() {
                *cell += j[i] * j[k];
            }
            b[i] -= j[i] * r;
        }
    }
    let x = solve6(a, b)?;
    Some([x[0] / reach, x[1] / reach, x[2] / reach, x[3], x[4], x[5]])
}

fn rms(pairs: &[(DVec3, DVec3, DVec3)]) -> f64 {
    let sum: f64 = pairs.iter().map(|(p, q, n)| (*p - *q).dot(*n).powi(2)).sum();
    (sum / pairs.len().max(1) as f64).sqrt()
}

/// Register the cloud onto `fixed` (the other cloud's sample, in world
/// coordinates): the move that brings it there, with its fit.
pub fn register(cloud: &dyn Cloud, fixed: &[[f64; 3]], voxel: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let voxel = sane_voxel(voxel);
    let fixed: Vec<DVec3> = fixed.iter().map(|p| DVec3::from_array(*p)).filter(|p| p.is_finite()).take(MOST_SAMPLE).collect();
    if fixed.len() < LEAST_PAIRS {
        return Err("The cloud to register onto gave too few points.".into());
    }
    let (moving, _) = sample(cloud, voxel, MOST_SAMPLE, &mut |v| progress(v * 0.3));
    if moving.len() < LEAST_PAIRS {
        return Err("This cloud has too few points to register.".into());
    }
    // Work about the middle of the fixed points, so turns are about a place in the data.
    let centre = fixed.iter().fold(DVec3::ZERO, |a, p| a + *p) / fixed.len() as f64;
    let fixed: Vec<DVec3> = fixed.iter().map(|p| *p - centre).collect();
    let stride = (moving.len() / MOST_MOVING).max(1);
    let moving: Vec<DVec3> = moving.iter().step_by(stride).map(|p| *p - centre).collect();
    let near = Near::build(&fixed, voxel * 2.0);
    let normals: Vec<Option<DVec3>> = fixed.iter().map(|p| normal_at(&near, *p)).collect();
    progress(0.4);
    let reach = (voxel * 10.0).max(1.0);
    let start = share_within(&near, &moving, reach);
    if start < LEAST_OVERLAP {
        return Err(format!(
            "The clouds do not overlap: only {:.0}% of this cloud lies within {} of the other. Move it roughly into place first, or pick a cloud of the same place.",
            start * 100.0,
            metres(reach)
        ));
    }
    let mut t = DMat4::IDENTITY;
    let mut rounds = 0;
    let mut settled = false;
    for _ in 0..MOST_ROUNDS {
        rounds += 1;
        let pairs = pairs_of(&near, &normals, &moving, t, reach, settled);
        if pairs.len() < LEAST_PAIRS {
            return Err("Too few surfaces are seen by both clouds to fit a move: registration needs ground, walls or roofs in both.".into());
        }
        let Some(x) = step(&pairs) else {
            return Err("The surfaces both clouds see do not hold the cloud in every direction (they are one plane, or one long wall), so no single move fits.".into());
        };
        let turn = DVec3::new(x[0], x[1], x[2]);
        let shift = DVec3::new(x[3], x[4], x[5]);
        let r = if turn.length() > 0.0 { DMat3::from_axis_angle(turn / turn.length(), turn.length()) } else { DMat3::IDENTITY };
        t = DMat4::from_mat3_translation(r, shift) * t;
        progress(0.4 + 0.55 * rounds as f32 / MOST_ROUNDS as f32);
        if settled && shift.length() < STILL_SHIFT && turn.length() < STILL_TURN {
            break;
        }
        // Small steps: the fit is near; now trim pairs that sit off their surfaces.
        settled = settled || (shift.length() < voxel * 0.5 && turn.length() < 0.2f64.to_radians());
    }
    let pairs = pairs_of(&near, &normals, &moving, t, reach, true);
    let fit = rms(&pairs);
    let placed: Vec<DVec3> = moving.iter().map(|p| t.transform_point3(*p)).collect();
    let overlap = share_within(&near, &placed, (voxel * 3.0).max(fit * 3.0));
    if overlap < LEAST_OVERLAP {
        return Err(format!("Once fitted, the clouds overlap on only {:.0}% of this cloud: too little to trust the move.", overlap * 100.0));
    }
    let world = DMat4::from_translation(centre) * t * DMat4::from_translation(-centre);
    let transform = world.to_cols_array();
    if !transform.iter().all(|v| v.is_finite()) {
        return Err("The fit did not settle on a move.".into());
    }
    let (_, turn, shift) = world.to_scale_rotation_translation();
    let degrees = turn.to_axis_angle().1.to_degrees();
    // How far the cloud's middle moves (the matrix's own shift is about the
    // world's origin, which may be far away).
    let middle = moving.iter().fold(DVec3::ZERO, |a, p| a + *p) / moving.len().max(1) as f64;
    let moved = (t.transform_point3(middle) - middle).length();
    let message = format!(
        "Fitted with RMS {} over {} pairs in {} rounds; overlap {:.0}%. The move: {} at the cloud's middle and {:.3}°. Apply moves the cloud.",
        metres(fit),
        pairs.len(),
        rounds,
        overlap * 100.0,
        metres(moved),
        degrees
    );
    let rows = vec![
        vec!["RMS".into(), metres(fit)],
        vec!["Pairs".into(), pairs.len().to_string()],
        vec!["Overlap".into(), format!("{:.1}%", overlap * 100.0)],
        vec!["Rounds".into(), rounds.to_string()],
        vec!["Middle moves".into(), metres(moved)],
        vec!["Shift".into(), format!("{:.4} m, {:.4} m, {:.4} m", shift.x, shift.y, shift.z)],
        vec!["Turn".into(), format!("{degrees:.4}°")],
    ];
    let matrix = (0..4).map(|r| world.row(r).to_array().iter().map(|v| format!("{v:.9}")).collect()).collect();
    let tables = vec![
        Table { title: "Registration".into(), columns: vec!["Measure".into(), "Value".into()], rows },
        Table { title: "Move".into(), columns: vec!["x".into(), "y".into(), "z".into(), "w".into()], rows: matrix },
    ];
    progress(1.0);
    Ok(Outcome { message, tables, transform: Some(transform), ..Outcome::default() })
}

/// A move a cloud can take: finite, affine, turning and scaling without
/// mirroring or flattening.
pub fn check_move(m: &[f64; 16]) -> Result<DMat4, String> {
    if !m.iter().all(|v| v.is_finite()) {
        return Err("The move holds numbers that are not finite.".into());
    }
    let t = DMat4::from_cols_array(m);
    if (t.row(3) - DVec4::new(0.0, 0.0, 0.0, 1.0)).abs().max_element() > 1e-9 {
        return Err("The move is not a turn, shift and scale.".into());
    }
    let det = DMat3::from_mat4(t).determinant();
    if !(det > 0.0) {
        return Err("The move would mirror or flatten the cloud.".into());
    }
    let scale = det.cbrt();
    if !(1e-3..=1e3).contains(&scale) {
        return Err(format!("The move scales the cloud by {scale:.4}, more than a cloud is moved by."));
    }
    Ok(t)
}

/// What every point of a cloud goes through when its index is built again:
/// a move (turn, shift and scale), or a conversion between coordinate
/// systems, which is not a move of one matrix.
#[derive(Clone, Copy, Debug)]
pub enum Motion {
    Affine(DMat4),
    Convert { from: crate::crs::Crs, to: crate::crs::Crs },
}

impl Motion {
    /// The motion a job asks for (checked); none for a job that is neither
    /// a move nor a conversion.
    pub fn of(job: &super::Job) -> Option<Result<Motion, String>> {
        match job {
            super::Job::Move { transform } => Some(check_move(transform).map(Motion::Affine)),
            super::Job::Convert { from, to } => Some(if from.horizontal.geographic() || to.horizontal.geographic() {
                Err("A cloud is converted between systems in metres only, not into or out of latitude and longitude.".into())
            } else {
                Ok(Motion::Convert { from: *from, to: *to })
            }),
            _ => None,
        }
    }

    pub fn apply(&self, p: DVec3) -> Result<DVec3, String> {
        match self {
            Motion::Affine(m) => Ok(m.transform_point3(p)),
            Motion::Convert { from, to } => crate::crs::convert(p.to_array(), *from, *to).map(DVec3::from_array),
        }
    }
}

/// Every point of a cloud, part by part, moved: a source to index the moved
/// cloud from. Each point keeps its place in its source; a part is loaded
/// only when reached.
pub struct MovedSource<F> {
    info: SourceInfo,
    from: [f64; 3],
    motion: Motion,
    parts: usize,
    next: usize,
    load: F,
    held: Points,
    at: usize,
}

impl<F: FnMut(usize) -> Result<Points, IoError>> MovedSource<F> {
    /// `load` gives the points of a part of `tree`, by its number.
    pub fn new(tree: &Octree, motion: Motion, load: F) -> MovedSource<F> {
        let mid = DVec3::from_array([0, 1, 2].map(|k| tree.origin[k] + f64::from((tree.min[k] + tree.max[k]) * 0.5)));
        // A middle that cannot be converted leaves its points to say so.
        let anchor = motion.apply(mid).unwrap_or(mid).to_array();
        let mut attrs = tree.attrs;
        // Classes travel with every moved cloud, so ones an analysis wrote are kept.
        attrs.insert(Attrs::CLASS);
        let info = SourceInfo { count: Some(tree.total), bounds: None, attrs, anchor, warnings: Vec::new(), crs: Vec::new(), layout: None };
        MovedSource { info, from: tree.origin, motion, parts: tree.nodes.len(), next: 0, load, held: Points::default(), at: 0 }
    }
}

impl<F: FnMut(usize) -> Result<Points, IoError>> PointSource for MovedSource<F> {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError> {
        let attrs = self.info.attrs;
        let mut appended = 0;
        while appended < max {
            if self.at >= self.held.len() {
                if self.next >= self.parts {
                    break;
                }
                self.held = (self.load)(self.next)?;
                self.next += 1;
                self.at = 0;
                continue;
            }
            let i = self.at;
            self.at += 1;
            let Some(p) = self.held.pos.get(i) else {
                continue;
            };
            let world = DVec3::new(self.from[0] + f64::from(p[0]), self.from[1] + f64::from(p[1]), self.from[2] + f64::from(p[2]));
            // No point is left out quietly: one that cannot be converted ends the job.
            let moved = self.motion.apply(world).map_err(|why| IoError::Unsupported(format!("A point at {:.3}, {:.3}, {:.3} could not be converted: {why}", world.x, world.y, world.z)))?;
            let pos = [(moved.x - origin[0]) as f32, (moved.y - origin[1]) as f32, (moved.z - origin[2]) as f32];
            if !pos.iter().all(|v| v.is_finite()) {
                continue;
            }
            out.pos.push(pos);
            out.index.push(self.held.index.get(i).copied().unwrap_or(0));
            out.class.push(self.held.class.get(i).copied().unwrap_or(0));
            if attrs.contains(Attrs::RGB) {
                out.rgb.push(self.held.rgb.get(i).copied().unwrap_or([0; 3]));
            }
            if attrs.contains(Attrs::INTENSITY) {
                out.intensity.push(self.held.intensity.get(i).copied().unwrap_or(0));
            }
            if attrs.contains(Attrs::RETURNS) {
                out.ret.push(self.held.ret.get(i).copied().unwrap_or(0));
            }
            appended += 1;
        }
        Ok(appended)
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.next = 0;
        self.at = 0;
        self.held = Points::default();
        Ok(())
    }
}

/// A cloud held in memory, moved: its index built again, each part freed as
/// it is read, so the cloud is held about twice at most.
pub fn rebuild_moved(built: Built, transform: [f64; 16], progress: &mut dyn FnMut(f32)) -> Result<Built, String> {
    rebuild_with(built, Motion::Affine(check_move(&transform)?), progress)
}

/// A cloud held in memory, every point moved or converted, its index built again.
pub fn rebuild_with(built: Built, motion: Motion, progress: &mut dyn FnMut(f32)) -> Result<Built, String> {
    let Built { tree, mut chunks, info } = built;
    let mut source = MovedSource::new(&tree, motion, |k| Ok(chunks.get_mut(k).map(std::mem::take).unwrap_or_default()));
    let mut moved = octree::build(&mut source, &BuildOpts::default(), progress).map_err(|e| e.to_string())?;
    moved.info.crs = info.crs;
    moved.info.warnings = info.warnings;
    Ok(moved)
}
