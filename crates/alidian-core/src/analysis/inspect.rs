//! Inspection: how far points stand from what was meant (a level, a plane
//! typed or fitted to the points inside a polygon, a surface grid), with
//! figures, a histogram, and the colours the Deviation mode draws them in.

use super::chart::Chart;
use super::classify::eigen_sym3;
use super::volume::inside;
use super::{Cloud, Grid, Outcome, Table};
use serde::{Deserialize, Serialize};

/// Bins in the histogram, each a tenth of the tolerance wide (four tolerances each side).
const BINS: usize = 80;
/// The narrowest tolerance taken (a tenth of a millimetre) and the widest, in metres.
pub const LEAST_TOLERANCE: f64 = 0.0001;
pub const MOST_TOLERANCE: f64 = 100.0;

/// What deviations are measured from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Reference {
    /// A level: a point's deviation is its height above it.
    Level { z: f64 },
    /// A plane through `at`: a point's deviation is how far it stands on the
    /// side its normal points to (the normal need not be of unit length).
    Plane { at: [f64; 3], normal: [f64; 3] },
    /// The plane fitted to the cloud's points inside a polygon (in plan);
    /// the worker fits it and measures from the plane.
    Fit { polygon: Vec<[f64; 2]> },
    /// A grid the engine keeps (a result's grid): height above it; points
    /// off the grid, or over its holes, have no deviation.
    Grid { result: u32, grid: usize },
}

/// A reference ready to measure with.
pub struct Ruler<'a> {
    kind: RulerKind<'a>,
}

enum RulerKind<'a> {
    Level(f64),
    Plane([f64; 3], [f64; 3]),
    Grid(&'a Grid),
    Nothing,
}

fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    (len.is_finite() && len > 1e-12).then(|| v.map(|c| c / len))
}

impl Reference {
    /// Measure with this reference; a grid reference reads `surface`.
    pub fn ruler<'a>(&self, surface: Option<&'a Grid>) -> Ruler<'a> {
        let kind = match self {
            Reference::Level { z } if z.is_finite() => RulerKind::Level(*z),
            Reference::Plane { at, normal } if at.iter().all(|v| v.is_finite()) => unit(*normal).map_or(RulerKind::Nothing, |n| RulerKind::Plane(*at, n)),
            Reference::Grid { .. } => surface.map_or(RulerKind::Nothing, RulerKind::Grid),
            _ => RulerKind::Nothing,
        };
        Ruler { kind }
    }

    /// A point's signed deviation; `None` where it cannot be measured.
    pub fn distance(&self, p: [f64; 3]) -> Option<f64> {
        self.ruler(None).distance(p)
    }

    /// The reference in words, as the message names it.
    pub fn words(&self) -> String {
        match self {
            Reference::Level { z } => format!("the level {z:.3} m"),
            Reference::Plane { at, normal } => {
                let n = unit(*normal).unwrap_or([0.0, 0.0, 1.0]);
                format!("the plane through ({:.3}, {:.3}, {:.3}), {:.2}° from level", at[0], at[1], at[2], tilt(n))
            }
            Reference::Fit { .. } => "a plane fitted inside a polygon".into(),
            Reference::Grid { .. } => "the grid".into(),
        }
    }
}

impl Ruler<'_> {
    pub fn distance(&self, p: [f64; 3]) -> Option<f64> {
        let d = match &self.kind {
            RulerKind::Level(z) => p[2] - z,
            RulerKind::Plane(at, n) => (p[0] - at[0]) * n[0] + (p[1] - at[1]) * n[1] + (p[2] - at[2]) * n[2],
            RulerKind::Grid(g) => p[2] - f64::from(g.sample(p[0], p[1])?),
            RulerKind::Nothing => return None,
        };
        d.is_finite().then_some(d)
    }
}

/// How far a plane with unit normal `n` leans from level, in degrees.
fn tilt(n: [f64; 3]) -> f64 {
    n[2].abs().clamp(0.0, 1.0).acos().to_degrees()
}

fn is_noise(class: Option<u8>) -> bool {
    matches!(class, Some(7 | 18))
}

/// The direction a symmetric 3x3 matrix spreads least in: the eigenvector
/// of its eigenvalue `l`, from the rows of `m - l I`.
pub(crate) fn least_axis(m: [[f64; 3]; 3], l: f64) -> Option<[f64; 3]> {
    let row = |i: usize| -> [f64; 3] { [0, 1, 2].map(|j| m[i][j] - if i == j { l } else { 0.0 }) };
    let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let (r0, r1, r2) = (row(0), row(1), row(2));
    let norm = |v: &[f64; 3]| v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    let best = [cross(r0, r1), cross(r0, r2), cross(r1, r2)].into_iter().max_by(|a, b| norm(a).total_cmp(&norm(b)))?;
    unit(best)
}

/// A plane's normal turned to point up, or for a wall (within about six
/// degrees of upright) east or north, whichever it faces more.
fn orient(n: [f64; 3]) -> [f64; 3] {
    let k = if n[2].abs() >= 0.1 {
        2
    } else if n[0].abs() >= n[1].abs() {
        0
    } else {
        1
    };
    if n[k] < 0.0 {
        n.map(|v| -v)
    } else {
        n
    }
}

/// The floor under a polygon is its lowest layer: the lowest point in each
/// half-metre cell, and points up to 10 cm above it. What stands on the
/// floor or hangs over it (a desk, a ceiling) is left out.
const LAYER_CELL: f64 = 0.5;
const FLOOR_BAND: f64 = 0.10;

/// A polygon checked: its outline (z left at 0) and its box in plan.
fn outline(polygon: &[[f64; 2]]) -> Result<(Vec<[f64; 3]>, [f64; 2], [f64; 2]), String> {
    if polygon.len() < 3 || polygon.iter().flatten().any(|v| !v.is_finite()) {
        return Err("A plane is fitted inside a polygon of three corners or more.".into());
    }
    let ring: Vec<[f64; 3]> = polygon.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in polygon {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if hi[0] - lo[0] > MOST_FLOOR_SIDE || hi[1] - lo[1] > MOST_FLOOR_SIDE {
        return Err(format!("A plane is fitted within {MOST_FLOOR_SIDE} m a side: draw a smaller polygon."));
    }
    Ok((ring, lo, hi))
}

/// The lowest point in each cell of a polygon's box (noise left out).
fn lowest_layer(cloud: &dyn Cloud, ring: &[[f64; 3]], lo: [f64; 2], hi: [f64; 2]) -> Result<Grid, String> {
    let cell = LAYER_CELL.max((hi[0] - lo[0]).max(hi[1] - lo[1]) / 4000.0);
    let mut g = Grid::new(lo, hi, cell)?;
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(w[0], w[1], ring) {
                continue;
            }
            if let Some((cc, rr)) = g.cell_of(w[0], w[1]) {
                if w[2] < g.get(cc, rr).map_or(f64::INFINITY, f64::from) {
                    g.set(cc, rr, w[2] as f32);
                }
            }
        }
        true
    });
    Ok(g)
}

/// Whether a point is in the floor's layer.
fn on_floor(w: [f64; 3], low: &Grid) -> bool {
    low.cell_of(w[0], w[1]).and_then(|(c, r)| low.get(c, r)).is_some_and(|z| w[2] <= f64::from(z) + FLOOR_BAND)
}

/// The plane fitted to the floor's layer inside a polygon: through its
/// points' middle, square to the way they spread least. Gives the plane, how
/// many points it was fitted to, and how many above the floor were left out.
pub fn fit_plane(cloud: &dyn Cloud, polygon: &[[f64; 2]]) -> Result<(Reference, usize, u64), String> {
    let (ring, lo, hi) = outline(polygon)?;
    let low = lowest_layer(cloud, &ring, lo, hi)?;
    fit_plane_over(cloud, &ring, lo, hi, &low)
}

fn fit_plane_over(cloud: &dyn Cloud, ring: &[[f64; 3]], lo: [f64; 2], hi: [f64; 2], low: &Grid) -> Result<(Reference, usize, u64), String> {
    // Sums taken from the first point found, so far-off coordinates keep their precision.
    let mut base: Option<[f64; 3]> = None;
    let (mut n, mut s, mut ss, mut above) = (0usize, [0.0f64; 3], [[0.0f64; 3]; 3], 0u64);
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(w[0], w[1], ring) {
                continue;
            }
            if !on_floor(*w, low) {
                above += 1;
                continue;
            }
            let b = *base.get_or_insert(*w);
            let d = [w[0] - b[0], w[1] - b[1], w[2] - b[2]];
            n += 1;
            for a in 0..3 {
                s[a] += d[a];
                for e in 0..3 {
                    ss[a][e] += d[a] * d[e];
                }
            }
        }
        true
    });
    if n < 3 {
        return Err(format!("The polygon holds {n} points of the cloud; a plane needs at least 3."));
    }
    let count = n as f64;
    let mean = s.map(|v| v / count);
    let mut cov = [[0.0f64; 3]; 3];
    for a in 0..3 {
        for e in 0..3 {
            cov[a][e] = ss[a][e] / count - mean[a] * mean[e];
        }
    }
    let [most, middle, least] = eigen_sym3(cov);
    if !(most > 0.0) || middle <= most * 1e-10 {
        return Err("The points in the polygon lie along a line: they give no plane.".into());
    }
    let normal = orient(least_axis(cov, least).ok_or("The points in the polygon give no plane.")?);
    let b = base.unwrap_or_default();
    Ok((Reference::Plane { at: [b[0] + mean[0], b[1] + mean[1], b[2] + mean[2]], normal }, n, above))
}

/// A length in metres to three places, or four when three would round it.
fn metres(v: f64) -> String {
    if ((v * 1000.0) - (v * 1000.0).round()).abs() < 1e-9 {
        format!("{v:.3}")
    } else {
        format!("{v:.4}")
    }
}

/// Every point's deviation from a reference (noise left out): how many were
/// measured, how many lie within the tolerance, the mean, spread, RMS and
/// extremes, and a histogram over four tolerances each side. A `Fit`
/// reference is fitted first; a `Grid` reference reads `surface`.
pub fn deviation(cloud: &dyn Cloud, against: &Reference, tolerance: f64, surface: Option<&Grid>, label: &str, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if !(LEAST_TOLERANCE..=MOST_TOLERANCE).contains(&tolerance) {
        return Err(format!("A tolerance is between {LEAST_TOLERANCE} m and {MOST_TOLERANCE} m."));
    }
    if let Some(g) = surface {
        g.check()?;
    }
    let (reference, fitted) = match against {
        Reference::Fit { polygon } => {
            let (plane, n, _) = fit_plane(cloud, polygon)?;
            (plane, Some(n))
        }
        Reference::Grid { .. } if surface.is_none() => return Err("This grid reference came without its grid: measure again from the grid.".into()),
        other => (other.clone(), None),
    };
    let ruler = reference.ruler(surface);
    if matches!(ruler.kind, RulerKind::Nothing) {
        return Err("The reference has no level, or no direction: nothing can be measured from it.".into());
    }
    let width = tolerance / 10.0;
    let start = -(BINS as f64 / 2.0) * width;
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut noise, mut unknown, mut within) = (0u64, 0u64, 0u64, 0u64);
    let (mut n, mut mean, mut m2, mut squares) = (0u64, 0.0f64, 0.0f64, 0.0f64);
    let (mut lowest, mut highest) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut bins, mut below, mut above) = ([0u64; BINS], 0u64, 0u64);
    let mut told = 0.0f32;
    cloud.each(&mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) {
                noise += 1;
                continue;
            }
            let Some(d) = ruler.distance(*w) else {
                unknown += 1;
                continue;
            };
            n += 1;
            let step = d - mean;
            mean += step / n as f64;
            m2 += step * (d - mean);
            squares += d * d;
            lowest = lowest.min(d);
            highest = highest.max(d);
            if d.abs() <= tolerance {
                within += 1;
            }
            let k = ((d - start) / width).floor();
            if k < 0.0 {
                below += 1;
            } else if k >= BINS as f64 {
                above += 1;
            } else if let Some(bin) = bins.get_mut(k as usize) {
                *bin += 1;
            }
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.01 {
            told = done;
            progress(done.min(1.0));
        }
        true
    });
    if n == 0 {
        return Err(match reference {
            Reference::Grid { .. } => "No point of the cloud lies over the grid.".into(),
            _ => "The cloud has no points to measure (noise is left out).".into(),
        });
    }
    let count = n as f64;
    let spread = (m2 / count).max(0.0).sqrt();
    let rms = (squares / count).sqrt();
    let share = 100.0 * within as f64 / count;
    let what = match (fitted, &reference) {
        (Some(k), Reference::Plane { normal, .. }) => format!("a plane fitted to {k} points in the polygon ({:.2}° from level)", tilt(*normal)),
        (None, Reference::Grid { .. }) if !label.is_empty() => format!("{label}, measured upright"),
        _ => reference.words(),
    };
    let tol = metres(tolerance);
    let mut message = format!("Deviation of {n} points from {what}: mean {mean:+.4} m, σ {spread:.4} m; {share:.1}% within ±{tol} m");
    if unknown > 0 {
        message.push_str(&format!("; {unknown} off the reference"));
    }
    if noise > 0 {
        message.push_str(&format!("; {noise} noise points left out"));
    }
    message.push('.');
    let edge = metres(4.0 * tolerance);
    let mut rows = vec![
        vec!["Points".to_string(), (n + unknown).to_string()],
        vec!["Measured".to_string(), n.to_string()],
        vec!["Off the reference".to_string(), unknown.to_string()],
        vec![format!("Within ±{tol} m"), format!("{within} ({share:.1}%)")],
        vec!["Mean".to_string(), format!("{mean:+.4} m")],
        vec!["Standard deviation".to_string(), format!("{spread:.4} m")],
        vec!["RMS".to_string(), format!("{rms:.4} m")],
        vec!["Lowest".to_string(), format!("{lowest:+.4} m")],
        vec!["Highest".to_string(), format!("{highest:+.4} m")],
        vec![format!("Below -{edge} m"), below.to_string()],
        vec![format!("Above +{edge} m"), above.to_string()],
    ];
    match &reference {
        Reference::Level { z } => rows.push(vec!["Level".into(), format!("{z:.3} m")]),
        Reference::Plane { at, normal } => {
            let u = unit(*normal).unwrap_or([0.0, 0.0, 1.0]);
            rows.push(vec!["Plane through".into(), format!("{:.3}, {:.3}, {:.3}", at[0], at[1], at[2])]);
            rows.push(vec!["Plane normal".into(), format!("{:.6}, {:.6}, {:.6}", u[0], u[1], u[2])]);
            rows.push(vec!["Plane from level".into(), format!("{:.3}°", tilt(u))]);
        }
        _ => {}
    }
    if noise > 0 {
        rows.push(vec!["Noise left out".into(), noise.to_string()]);
    }
    let table = Table { title: "Deviation".into(), columns: vec!["Measure".into(), "Value".into()], rows };
    let mut line = Vec::with_capacity(BINS * 2);
    for (k, points) in bins.iter().enumerate() {
        let from = start + k as f64 * width;
        line.push([from, *points as f64]);
        line.push([from + width, *points as f64]);
    }
    let chart = Chart { title: "Deviations".into(), x: "Deviation".into(), y: "Points".into(), line, breaks: Vec::new(), dots: Vec::new() };
    Ok(Outcome { message, tables: vec![table], charts: vec![chart], reference: Some(reference), ..Outcome::default() })
}

/// The colour a point is drawn in under the Deviation mode: grey at the
/// reference, tinting toward pale blue (below) or red (above) up to the
/// tolerance, full blue or red past it, deepening out to three tolerances;
/// a darker grey where it has no deviation.
pub fn deviation_colour(d: Option<f64>, tolerance: f64) -> [u8; 4] {
    const NEUTRAL: [f64; 3] = [200.0, 202.0, 206.0];
    const UNKNOWN: [u8; 4] = [96, 100, 108, 255];
    const BLUE: [[f64; 3]; 3] = [[150.0, 176.0, 226.0], [40.0, 100.0, 235.0], [18.0, 40.0, 140.0]];
    const RED: [[f64; 3]; 3] = [[228.0, 160.0, 150.0], [232.0, 58.0, 44.0], [128.0, 18.0, 14.0]];
    let Some(d) = d.filter(|d| d.is_finite()) else {
        return UNKNOWN;
    };
    let t = d / tolerance.max(1e-12);
    let [pale, full, deep] = if t < 0.0 { BLUE } else { RED };
    let mix = |a: [f64; 3], b: [f64; 3], f: f64| [0, 1, 2].map(|k| (a[k] + (b[k] - a[k]) * f).round().clamp(0.0, 255.0) as u8);
    let a = t.abs();
    let [r, g, b] = if a <= 1.0 { mix(NEUTRAL, pale, a) } else { mix(full, deep, ((a - 1.0) / 2.0).min(1.0)) };
    [r, g, b, 255]
}

/// Slices a column is cut into, up its height, and the fewest points it may have.
const SLICE: f64 = 0.25;
const LEAST_COLUMN_POINTS: usize = 50;
/// The shortest run of height a lean is measured over.
const LEAST_COLUMN_HEIGHT: f64 = 0.5;
/// The largest box side taken, in metres.
const MOST_BOX_SIDE: f64 = 1000.0;

/// Whether a place lies in an upright box: its middle, its length (along
/// its heading), width and height, and its heading in radians.
pub(crate) fn in_box(p: [f64; 3], center: [f64; 3], size: [f64; 3], yaw: f64) -> bool {
    let (dx, dy, dz) = (p[0] - center[0], p[1] - center[1], p[2] - center[2]);
    let (s, c) = yaw.sin_cos();
    let (along, across) = (dx * c + dy * s, -dx * s + dy * c);
    along.abs() <= size[0] * 0.5 && across.abs() <= size[1] * 0.5 && dz.abs() <= size[2] * 0.5
}

/// One slice up a column: its points' sums (from the box's middle), how
/// many, and their extent in plan.
#[derive(Clone, Copy)]
struct Slice {
    sum: [f64; 3],
    n: f64,
    lo: [f64; 2],
    hi: [f64; 2],
}

/// The lean of a column of points in a box (noise left out): the middle of
/// each 0.25 m slice up its height, slices much wider than the column (a
/// floor or soffit caught in the box) left out, the line that best fits the
/// middles, its tilt from upright (degrees, and as 1 in n), which way it
/// leans (clockwise from north), and how far its top stands off its bottom.
pub fn verticality(cloud: &dyn Cloud, name: &str, center: [f64; 3], size: [f64; 3], yaw: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if !center.iter().chain(&size).all(|v| v.is_finite()) || !yaw.is_finite() || size.iter().any(|v| *v <= 0.0 || *v > MOST_BOX_SIDE) {
        return Err(format!("A box is from a millimetre to {MOST_BOX_SIDE} m a side."));
    }
    let reach = 0.5 * (size[0] * size[0] + size[1] * size[1]).sqrt();
    let lo = [center[0] - reach, center[1] - reach, center[2] - size[2] * 0.5];
    let hi = [center[0] + reach, center[1] + reach, center[2] + size[2] * 0.5];
    let slices = ((size[2] / SLICE).ceil() as usize).max(1);
    let mut cut = vec![Slice { sum: [0.0; 3], n: 0.0, lo: [f64::MAX; 2], hi: [f64::MIN; 2] }; slices];
    let (mut n, mut low, mut high) = (0usize, f64::INFINITY, f64::NEG_INFINITY);
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in(lo, hi, &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !in_box(*w, center, size, yaw) {
                continue;
            }
            let k = (((w[2] - lo[2]) / SLICE).floor().max(0.0) as usize).min(slices - 1);
            if let Some(s) = cut.get_mut(k) {
                let d = [w[0] - center[0], w[1] - center[1], w[2] - center[2]];
                for a in 0..3 {
                    s.sum[a] += d[a];
                }
                for a in 0..2 {
                    s.lo[a] = s.lo[a].min(d[a]);
                    s.hi[a] = s.hi[a].max(d[a]);
                }
                s.n += 1.0;
            }
            n += 1;
            low = low.min(w[2]);
            high = high.max(w[2]);
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            progress(done.min(1.0));
        }
        true
    });
    if n < LEAST_COLUMN_POINTS {
        return Err(format!("The box holds {n} points of the cloud: a column needs at least {LEAST_COLUMN_POINTS}."));
    }
    let height = high - low;
    // Slices much wider than the column's own are a floor, a soffit or a fitting: left out.
    let full: Vec<&Slice> = cut.iter().filter(|s| s.n >= 3.0).collect();
    let mut widths: Vec<f64> = full.iter().map(|s| (s.hi[0] - s.lo[0]).max(s.hi[1] - s.lo[1])).collect();
    widths.sort_by(f64::total_cmp);
    let usual = widths.get(widths.len() / 2).copied().unwrap_or(0.0);
    let kept: Vec<&&Slice> = full.iter().filter(|s| (s.hi[0] - s.lo[0]).max(s.hi[1] - s.lo[1]) <= usual * 1.5 + 0.02).collect();
    let left_out = full.len() - kept.len();
    let middles: Vec<[f64; 3]> = kept.iter().map(|s| [s.sum[0] / s.n, s.sum[1] / s.n, s.sum[2] / s.n]).collect();
    if height < LEAST_COLUMN_HEIGHT || middles.len() < 3 {
        return Err(format!("The points in the box are {height:.2} m tall: a lean is measured over at least {LEAST_COLUMN_HEIGHT} m of a column."));
    }
    // x and y against height, by least squares.
    let m = middles.len() as f64;
    let mean = middles.iter().fold([0.0; 3], |a, p| [a[0] + p[0], a[1] + p[1], a[2] + p[2]]).map(|v| v / m);
    let (mut szz, mut szx, mut szy) = (0.0, 0.0, 0.0);
    for p in &middles {
        let dz = p[2] - mean[2];
        szz += dz * dz;
        szx += dz * (p[0] - mean[0]);
        szy += dz * (p[1] - mean[1]);
    }
    if !(szz > 0.0) {
        return Err("The slices of the column are all at one height: no lean can be measured.".into());
    }
    let (ax, ay) = (szx / szz, szy / szz);
    let lean = ax.hypot(ay);
    let tilt = lean.atan().to_degrees();
    let toward = ax.atan2(ay).to_degrees().rem_euclid(360.0);
    let offset = lean * height;
    // The middle up the column, from the fitted axis at its foot.
    let foot = [mean[0] + ax * (low - center[2] - mean[2]), mean[1] + ay * (low - center[2] - mean[2])];
    let line: Vec<[f64; 2]> = middles.iter().map(|p| [p[2] + center[2] - low, (p[0] - foot[0]).hypot(p[1] - foot[1])]).collect();
    let chart = Chart { title: format!("{name}: middle up its height"), x: "Height".into(), y: "Offset".into(), line, breaks: Vec::new(), dots: Vec::new() };
    let upright = lean < 1e-6;
    let mut message = if upright {
        format!("{name} stands upright: no lean measured over {height:.2} m.")
    } else {
        format!("{name} leans {tilt:.3}° (1 in {:.0}) toward {toward:.0}° from north: its top stands {:.0} mm off its bottom over {height:.2} m.", 1.0 / lean, offset * 1000.0)
    };
    if left_out > 0 {
        message.push_str(&format!(" {left_out} slice{} wider than the column left out (a floor, soffit or fitting in the box).", if left_out == 1 { "" } else { "s" }));
    }
    let rows = vec![
        vec!["Points".to_string(), n.to_string()],
        vec!["Height".to_string(), format!("{height:.3} m")],
        vec!["Slices".to_string(), format!("{} of {SLICE} m ({left_out} left out)", middles.len())],
        vec!["Tilt".to_string(), format!("{tilt:.4}°")],
        vec!["Tilt as 1 in".to_string(), if upright { "upright".into() } else { format!("{:.0}", 1.0 / lean) }],
        vec!["Toward".to_string(), if upright { "upright".into() } else { format!("{toward:.1}° from north") }],
        vec!["Top off the bottom".to_string(), format!("{offset:.4} m")],
    ];
    let table = Table { title: "Verticality".into(), columns: vec!["Measure".into(), "Value".into()], rows };
    Ok(Outcome { message, tables: vec![table], charts: vec![chart], ..Outcome::default() })
}

/// ASTM E1155 reads a floor every foot along sample lines; here the lines
/// run both ways, this far apart.
const FOOT: f64 = 0.3048;
const LINE_GAP: f64 = 3.0;
/// The floor's heights are kept in cells this fine (coarser for a big floor, to keep within the cells).
const FLOOR_CELL: f64 = 0.05;
const MOST_FLOOR_CELLS: f64 = 8_000_000.0;
/// The widest floor measured, in metres.
const MOST_FLOOR_SIDE: f64 = 2000.0;
/// F-numbers past this are given as "999+".
const MOST_F: f64 = 999.0;

/// An F-number in words: one place, or "999+" for a floor flatter or more
/// level than can be told.
fn f_number(f: f64) -> String {
    if f.is_nan() {
        "not known".into()
    } else if f >= MOST_F {
        "999+".into()
    } else {
        format!("{f:.1}")
    }
}

/// The F-number of a set of readings (in inches): `k` / (3 σ + |mean|).
fn f_of(values: &[f64], k: f64) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let spread = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
    let below = 3.0 * spread + mean.abs();
    if below > 0.0 {
        k / below
    } else {
        f64::INFINITY
    }
}

/// Lines' F-numbers put together as E1155 pools readings: the root of
/// all readings over each line's readings divided by its F-number squared
/// (its worked example: 100 readings at 24.5 and 80 at 40 give 28.8).
pub fn composite(lines: &[(usize, f64)]) -> f64 {
    let n: usize = lines.iter().map(|(n, _)| n).sum();
    let weighed: f64 = lines.iter().map(|(n, f)| *n as f64 / (f * f)).sum();
    if n == 0 {
        f64::NAN
    } else if weighed > 0.0 {
        (n as f64 / weighed).sqrt()
    } else {
        f64::INFINITY
    }
}

/// A floor inside a polygon (its lowest layer): the plane fitted to its
/// points, their deviations from it, and its F-numbers (ASTM E1155):
/// flatness FF from the change between successive one-foot slopes,
/// levelness FL from ten-foot differences in height, read every foot along
/// lines 3 m apart both ways. The scan's own noise limits what F-numbers it
/// can show: that limit is worked out from the scatter within cells and given.
pub fn flatness(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let (ring, lo, hi) = outline(polygon)?;
    let low = lowest_layer(cloud, &ring, lo, hi)?;
    let (plane, fitted, above) = fit_plane_over(cloud, &ring, lo, hi, &low)?;
    let Reference::Plane { at, normal } = plane else {
        return Err("The floor gives no plane.".into());
    };
    let n = unit(normal).ok_or("The floor gives no plane.")?;
    if n[2].abs() < 0.5 {
        return Err("The points in the polygon are not a floor: their plane stands more than 60° from level.".into());
    }
    let cell = FLOOR_CELL.max(((hi[0] - lo[0]) * (hi[1] - lo[1]) / MOST_FLOOR_CELLS).sqrt());
    let mut heights = Grid::new(lo, hi, cell)?;
    // Each cell: the sum of its points' deviations, of their squares, and how many.
    let mut sums = vec![(0.0f64, 0.0f64, 0u32); heights.values.len()];
    let (mut count, mut mean, mut m2, mut lowest, mut highest) = (0u64, 0.0f64, 0.0f64, f64::INFINITY, f64::NEG_INFINITY);
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(w[0], w[1], &ring) || !on_floor(*w, &low) {
                continue;
            }
            let d = (w[0] - at[0]) * n[0] + (w[1] - at[1]) * n[1] + (w[2] - at[2]) * n[2];
            count += 1;
            let step = d - mean;
            mean += step / count as f64;
            m2 += step * (d - mean);
            lowest = lowest.min(d);
            highest = highest.max(d);
            // Kept as deviations from the plane, which do not depend on where
            // in its cell a point lies, as heights on a slope would.
            if let Some((cc, rr)) = heights.cell_of(w[0], w[1]) {
                if let Some(s) = sums.get_mut(rr * heights.cols + cc) {
                    s.0 += d;
                    s.1 += d * d;
                    s.2 += 1;
                }
            }
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            progress(done.min(1.0));
        }
        true
    });
    for (v, (sum, _, k)) in heights.values.iter_mut().zip(&sums) {
        *v = if *k > 0 { (sum / f64::from(*k)) as f32 } else { f32::NAN };
    }
    // The scan's noise: the scatter of points within their cells, and what it
    // leaves in a reading (a bilinear mean of cell means).
    let (mut scatter, mut freedom, mut filled, mut points_in) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (sum, squares, k) in sums.iter().filter(|(_, _, k)| *k > 0) {
        let k = f64::from(*k);
        filled += 1.0;
        points_in += k;
        if k >= 2.0 {
            scatter += (squares - sum * sum / k).max(0.0);
            freedom += k - 1.0;
        }
    }
    let point_noise = if freedom > 0.0 { (scatter / freedom).sqrt() } else { 0.0 };
    let reading_noise = if filled > 0.0 { point_noise * 0.67 / (points_in / filled).sqrt() } else { 0.0 };
    let inch = |m: f64| m / 0.0254;
    let (ff_limit, fl_limit) = if reading_noise > 0.0 { (4.57 / (3.0 * 6f64.sqrt() * inch(reading_noise)), 12.5 / (3.0 * 2f64.sqrt() * inch(reading_noise))) } else { (f64::INFINITY, f64::INFINITY) };
    // Readings every foot along lines both ways (the plane's height there,
    // and the deviation in height); a run breaks where the floor does.
    let plane_at = |x: f64, y: f64| at[2] - (n[0] * (x - at[0]) + n[1] * (y - at[1])) / n[2];
    let (mut ff_lines, mut fl_lines, mut lines, mut readings) = (Vec::new(), Vec::new(), 0usize, 0usize);
    for along_x in [true, false] {
        let (a, b) = if along_x { (1, 0) } else { (0, 1) };
        let gaps = ((hi[a] - lo[a] - LINE_GAP * 0.5) / LINE_GAP).floor().max(-1.0) as i64 + 1;
        for g in 0..gaps.max(0) {
            let across = lo[a] + LINE_GAP * 0.5 + g as f64 * LINE_GAP;
            let mut runs: Vec<Vec<f64>> = vec![Vec::new()];
            let steps = ((hi[b] - lo[b]) / FOOT).floor().max(0.0) as i64;
            for k in 0..=steps {
                let t = lo[b] + k as f64 * FOOT;
                let (x, y) = if along_x { (t, across) } else { (across, t) };
                let reading = inside(x, y, &ring).then(|| heights.sample(x, y)).flatten();
                match (reading, runs.last_mut()) {
                    (Some(d), Some(run)) => run.push(plane_at(x, y) + f64::from(d) / n[2]),
                    (None, Some(run)) if !run.is_empty() => runs.push(Vec::new()),
                    _ => {}
                }
            }
            let mut used = false;
            for run in runs.iter().filter(|r| r.len() >= 3) {
                let slopes: Vec<f64> = run.windows(2).map(|w| inch(w[1] - w[0])).collect();
                let q: Vec<f64> = slopes.windows(2).map(|w| w[1] - w[0]).collect();
                let tens: Vec<f64> = run.windows(11).map(|w| inch(w[10] - w[0])).collect();
                ff_lines.push((q.len(), f_of(&q, 4.57)));
                if !tens.is_empty() {
                    fl_lines.push((tens.len(), f_of(&tens, 12.5)));
                }
                readings += run.len();
                used = true;
            }
            lines += usize::from(used);
        }
    }
    if ff_lines.is_empty() {
        return Err("The polygon is too small for F-numbers: a sample line needs three readings a foot apart on the floor.".into());
    }
    let (ff, fl) = (composite(&ff_lines), composite(&fl_lines));
    let spread = (m2 / count.max(1) as f64).max(0.0).sqrt();
    let mm = |m: f64| format!("{:.1} mm", m * 1000.0);
    let range = highest - lowest;
    let fl_words = if fl.is_nan() { "FL not known (lines shorter than 10 ft)".to_string() } else { format!("FL {}", f_number(fl)) };
    let mut message = format!("{name}: FF {}, {fl_words}; σ {} from its plane, range {}, over {count} points on {lines} sample lines.", f_number(ff), mm(spread), mm(range));
    let near = |f: f64, limit: f64| limit.is_finite() && f.is_finite() && f >= 0.7 * limit;
    if near(ff, ff_limit) || near(fl, fl_limit) {
        message.push_str(&format!(" These are near what the scan's noise allows ({} a point: FF up to about {}, FL up to about {}): the floor may be flatter than they say.", mm(point_noise), f_number(ff_limit), f_number(fl_limit)));
    }
    if above > 0 {
        message.push_str(&format!(" {above} points above the floor left out."));
    }
    let rows = vec![
        vec!["Points".to_string(), count.to_string()],
        vec!["Plane fitted to".to_string(), format!("{fitted} points")],
        vec!["Above the floor, left out".to_string(), above.to_string()],
        vec!["Plane from level".to_string(), format!("{:.3}°", tilt(n))],
        vec!["Mean deviation".to_string(), format!("{:+.1} mm", mean * 1000.0)],
        vec!["Standard deviation".to_string(), mm(spread)],
        vec!["Lowest".to_string(), format!("{:+.1} mm", lowest * 1000.0)],
        vec!["Highest".to_string(), format!("{:+.1} mm", highest * 1000.0)],
        vec!["Range".to_string(), mm(range)],
        vec!["FF".to_string(), f_number(ff)],
        vec!["FL".to_string(), f_number(fl)],
        vec!["Noise a point".to_string(), mm(point_noise)],
        vec!["FF the scan can show".to_string(), f_number(ff_limit)],
        vec!["FL the scan can show".to_string(), f_number(fl_limit)],
        vec!["Sample lines".to_string(), lines.to_string()],
        vec!["Readings".to_string(), readings.to_string()],
    ];
    let table = Table { title: "Flatness".into(), columns: vec!["Measure".into(), "Value".into()], rows };
    Ok(Outcome { message, tables: vec![table], ..Outcome::default() })
}

/// Left out of clearances: noise, and the wires, towers and their fittings themselves.
fn is_wire_or_noise(class: Option<u8>) -> bool {
    matches!(class, Some(7 | 13 | 14 | 15 | 16 | 18))
}

/// The farthest a clearance looks from its line, the most segment places
/// its look-up holds, and the most vertices a line may have.
const MOST_REACH: f64 = 100.0;
const MOST_PLACES: f64 = 2_000_000.0;
const MOST_LINE_POINTS: usize = 2000;

/// The plan distance along a line to each of its corners.
fn plan_stations(line: &[[f64; 3]]) -> Vec<f64> {
    let mut at = vec![0.0];
    for w in line.windows(2) {
        at.push(at.last().copied().unwrap_or(0.0) + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    at
}

/// A run of values along a line as a chart line: one point a bin where the
/// value is known, a break across bins where it is not.
fn binned(values: &[f64], bin: f64, length: f64) -> (Vec<[f64; 2]>, Vec<usize>) {
    let (mut line, mut breaks, mut open) = (Vec::new(), Vec::new(), false);
    for (k, v) in values.iter().enumerate() {
        if v.is_finite() {
            if !open && !line.is_empty() {
                breaks.push(line.len());
            }
            line.push([((k as f64 + 0.5) * bin).min(length), *v]);
            open = true;
        } else {
            open = false;
        }
    }
    (line, breaks)
}

/// Clearance from a drawn line (a wire, a soffit, a gauge): the nearest of
/// the cloud's points within `reach` of it in 3D (noise, wires and towers
/// left out), where along the line that is, the least distance bin by bin
/// along it, and with a DTM the line's height above the ground along it.
#[allow(clippy::too_many_arguments)]
pub fn clearance(cloud: &dyn Cloud, name: &str, line: &[[f64; 3]], reach: f64, ground: Option<&Grid>, ground_label: &str, wires: bool, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if line.len() > MOST_LINE_POINTS {
        return Err(format!("{name} has {} corners: a clearance takes a line of at most {MOST_LINE_POINTS} corners. Simplify it, or split it.", line.len()));
    }
    let line: Vec<[f64; 3]> = line.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if line.len() < 2 {
        return Err("A clearance needs a line of two points or more.".into());
    }
    if !(0.05..=MOST_REACH).contains(&reach) {
        return Err(format!("A clearance looks from 5 cm to {MOST_REACH} m from its line."));
    }
    if let Some(g) = ground {
        g.check()?;
    }
    let at = plan_stations(&line);
    let length = at.last().copied().unwrap_or(0.0);
    if !(length > 0.0 && length.is_finite()) {
        return Err("The line has no length in plan.".into());
    }
    let bin = (length / 2000.0).max(1.0);
    let bins = (length / bin).ceil() as usize + 1;
    // Segments by the plan cells their reach covers.
    let (places, lo, hi, cell) = segment_places(&line, reach, length)?;
    let mut least = vec![f64::INFINITY; bins];
    let (mut within, mut best, mut wire_points): (u64, Option<(f64, f64, [f64; 3])>, u64) = (0, None, 0);
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in(lo, hi, &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            let class = c.class.get(i).copied();
            if is_noise(class) {
                continue;
            }
            let left_out = !wires && is_wire_or_noise(class);
            let Some(segments) = places.get(&((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64)) else {
                continue;
            };
            let mut near: Option<(f64, f64)> = None;
            for s in segments {
                let (Some(a), Some(b), Some(s0), Some(s1)) = (line.get(*s), line.get(s + 1), at.get(*s), at.get(s + 1)) else {
                    continue;
                };
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                let t = if len2 > 0.0 { (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / len2).clamp(0.0, 1.0) } else { 0.0 };
                let gap = ((p[0] - a[0] - t * d[0]).powi(2) + (p[1] - a[1] - t * d[1]).powi(2) + (p[2] - a[2] - t * d[2]).powi(2)).sqrt();
                if gap <= reach && near.is_none_or(|(g, _)| gap < g) {
                    near = Some((gap, s0 + t * (s1 - s0)));
                }
            }
            if left_out {
                // Counted, so the result can say what it did not measure.
                wire_points += u64::from(near.is_some());
                continue;
            }
            if let Some((gap, along)) = near {
                within += 1;
                if let Some(slot) = least.get_mut(((along / bin) as usize).min(bins - 1)) {
                    *slot = slot.min(gap);
                }
                if best.is_none_or(|(g, _, _)| gap < g) {
                    best = Some((gap, along, *p));
                }
            }
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            progress(done.min(1.0));
        }
        true
    });
    let (points, breaks) = binned(&least, bin, length);
    let mut charts = vec![Chart { title: format!("{name}: clearance along it"), x: "Along".into(), y: "Clearance".into(), line: points, breaks, dots: Vec::new() }];
    let mut rows = vec![vec!["Points within reach".to_string(), within.to_string()], vec!["Reach".to_string(), format!("{reach} m")]];
    let mut message = match best {
        Some((gap, along, p)) => {
            rows.push(vec!["Nearest".into(), format!("{gap:.3} m")]);
            rows.push(vec!["Nearest, along".into(), format!("{along:.2} m")]);
            rows.push(vec!["Nearest point".into(), format!("{:.3}, {:.3}, {:.3}", p[0], p[1], p[2])]);
            format!("{name}: the nearest point is {gap:.2} m away, {along:.1} m along, at ({:.2}, {:.2}, {:.2}); {within} points within {reach} m.", p[0], p[1], p[2])
        }
        None => format!("No point of the cloud comes within {reach} m of {name}."),
    };
    if wire_points > 0 {
        message.push_str(&format!(" {wire_points} wire and tower points within {reach} m were left out: count wires and towers in to measure to them."));
        rows.push(vec!["Wire and tower points left out".into(), wire_points.to_string()]);
    }
    let above_what = if ground_label.is_empty() { "the ground".to_string() } else { ground_label.to_string() };
    // Height above the ground along the line.
    if let Some(g) = ground {
        let mut above = vec![f64::NAN; bins];
        let mut seg = 0;
        for (k, slot) in above.iter_mut().enumerate() {
            let s = ((k as f64 + 0.5) * bin).min(length);
            while seg + 2 < at.len() && at.get(seg + 1).is_some_and(|x| *x < s) {
                seg += 1;
            }
            let (Some(a), Some(b), Some(s0), Some(s1)) = (line.get(seg), line.get(seg + 1), at.get(seg), at.get(seg + 1)) else {
                break;
            };
            let t = if s1 - s0 > 0.0 { ((s - s0) / (s1 - s0)).clamp(0.0, 1.0) } else { 0.0 };
            let q = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
            if let Some(z) = g.sample(q[0], q[1]) {
                *slot = q[2] - f64::from(z);
            }
        }
        let lowest = above.iter().enumerate().filter(|(_, v)| v.is_finite()).min_by(|a, b| a.1.total_cmp(b.1)).map(|(k, v)| (*v, ((k as f64 + 0.5) * bin).min(length)));
        if let Some((h, along)) = lowest {
            rows.push(vec!["Lowest above the ground".into(), format!("{h:.3} m")]);
            rows.push(vec!["Lowest, along".into(), format!("{along:.2} m")]);
            message.push_str(&format!(" The line is {h:.2} m above {above_what} at its lowest, {along:.1} m along."));
        } else {
            message.push_str(" The line does not pass over the DTM.");
        }
        let (points, breaks) = binned(&above, bin, length);
        charts.push(Chart { title: format!("{name}: height above the ground"), x: "Along".into(), y: "Above ground".into(), line: points, breaks, dots: Vec::new() });
    }
    let table = Table { title: "Clearance".into(), columns: vec!["Measure".into(), "Value".into()], rows };
    Ok(Outcome { message, tables: vec![table], charts, ..Outcome::default() })
}

/// What an encroachment search finds: a cluster of points standing too
/// high, as an upright box round it, with its height above the ground.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FoundBox {
    pub center: [f64; 3],
    pub size: [f64; 3],
    pub height: f64,
    pub points: u64,
    /// What it is (pole, sign, tree, object), or empty for an encroachment.
    #[serde(default)]
    pub kind: String,
    /// Its larger side in plan.
    #[serde(default)]
    pub width: f64,
}

/// What stands more than `above` metres over the ground inside a zone (the
/// ground: a DTM, else the lowest point in each 2 m cell), gathered into
/// clusters of touching half-metre voxels, each a box with its height.
#[allow(clippy::too_many_arguments)]
pub fn encroachment(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], above: f64, ground: Option<&Grid>, ground_label: &str, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    use super::extract::{clusters, left_unsaid, measure, standing, zone, zone_ground, LEAST_CLUSTER, MOST_BOXES};
    let (ring, lo, hi) = zone(polygon)?;
    if !(0.0..=1000.0).contains(&above) {
        return Err("The height is from 0 to 1000 m above the ground.".into());
    }
    let ground = zone_ground(cloud, lo, hi, ground, ground_label)?;
    let (voxels, counts) = standing(cloud, name, &ring, lo, hi, &ground, above, progress)?;
    let mut found: Vec<FoundBox> = Vec::new();
    for members in clusters(&voxels) {
        let Some((points, blo, bhi, height, width)) = measure(&voxels, &members, |_| true) else {
            continue;
        };
        if points >= LEAST_CLUSTER {
            let center = [0, 1, 2].map(|a| (blo[a] + bhi[a]) * 0.5);
            let size = [0, 1, 2].map(|a| (bhi[a] - blo[a]).max(0.1));
            found.push(FoundBox { center, size, height, points, kind: String::new(), width });
        }
    }
    found.sort_by(|a, b| b.points.cmp(&a.points).then(a.center[0].total_cmp(&b.center[0])));
    let all = found.len();
    let tallest = found.iter().map(|b| b.height).fold(None, |m: Option<f64>, h| Some(m.map_or(h, |m| m.max(h))));
    found.truncate(MOST_BOXES);
    let how = ground.words();
    let mut message = match tallest {
        Some(tallest) => format!("{all} encroachment{} in {name}, more than {above} m above {how}: the tallest stands {tallest:.1} m above it.", if all == 1 { "" } else { "s" }),
        None => format!("Nothing in {name} stands more than {above} m above {how}."),
    };
    message.push_str(&left_unsaid(all, &counts));
    let rows = found
        .iter()
        .enumerate()
        .map(|(k, b)| vec![format!("{}", k + 1), b.points.to_string(), format!("{:.2}", b.height), format!("{:.2}", b.center[0]), format!("{:.2}", b.center[1]), format!("{:.2}", b.center[2]), format!("{:.1} × {:.1} × {:.1}", b.size[0], b.size[1], b.size[2])])
        .collect();
    let table = Table { title: "Encroachments".into(), columns: ["Encroachment", "Points", "Above ground (m)", "X", "Y", "Z", "Size (m)"].map(String::from).to_vec(), rows };
    Ok(Outcome { message, tables: vec![table], boxes: found, ..Outcome::default() })
}

/// Bins round a tunnel's axis, each this many degrees.
const BIN_DEGREES: f64 = 5.0;
const MOST_SECTIONS_ALONG: f64 = 2000.0;

/// A tunnel dug along a line against its design radius, section by section:
/// the points within half `slab` of each station (every `every` metres, and
/// at the end), how far each stands beyond the design (overbreak) or within
/// it (underbreak), and the areas between the design circle and the mean
/// dug profile in 5° bins round the axis.
pub fn overbreak(cloud: &dyn Cloud, name: &str, line: &[[f64; 3]], radius: f64, every: f64, slab: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if line.len() > MOST_LINE_POINTS {
        return Err(format!("{name} has {} corners: a tunnel's axis is a line of at most {MOST_LINE_POINTS} corners. Simplify it, or split it.", line.len()));
    }
    let line: Vec<[f64; 3]> = line.iter().filter(|p| p.iter().all(|v| v.is_finite())).copied().collect();
    if line.len() < 2 {
        return Err("A tunnel needs its axis, a line of two points or more.".into());
    }
    if !(0.3..=50.0).contains(&radius) {
        return Err("A design radius is from 0.3 m to 50 m.".into());
    }
    if !(0.1..=1000.0).contains(&every) || !(0.02..=10.0).contains(&slab) || slab > every {
        return Err("Sections are 0.1 m to 1000 m apart, each 2 cm to 10 m thick (no thicker than the gap between them).".into());
    }
    let at = plan_stations(&line);
    let length = at.last().copied().unwrap_or(0.0);
    if !(length > 0.0 && length.is_finite()) {
        return Err("The tunnel's axis has no length in plan.".into());
    }
    let full = (length / every).floor();
    let count = full + 1.0 + if length - full * every > 1e-9 { 1.0 } else { 0.0 };
    if !(count <= MOST_SECTIONS_ALONG) {
        return Err(format!("Sections every {every} m along {length:.1} m would make {count:.0}: at most {MOST_SECTIONS_ALONG}."));
    }
    let stations: Vec<f64> = (0..count as usize).map(|k| (k as f64 * every).min(length)).collect();
    let reach = 2.0 * radius;
    let (places, lo, hi, cell) = segment_places(&line, reach, length)?;
    let bins = (360.0 / BIN_DEGREES) as usize;
    // Each section: points, most over, most under, and each bin's sum of distances and count.
    let mut found = vec![(0u64, f64::NEG_INFINITY, f64::NEG_INFINITY, vec![(0.0f64, 0u32); bins]); stations.len()];
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    let last = line.len() - 2;
    cloud.each_in(lo, hi, &mut |c| {
        for (i, p) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) {
                continue;
            }
            let Some(segments) = places.get(&((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64)) else {
                continue;
            };
            // The nearest place on the axis, square to it.
            let mut near: Option<(f64, usize, f64)> = None;
            for s in segments {
                let (Some(a), Some(b)) = (line.get(*s), line.get(s + 1)) else {
                    continue;
                };
                let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
                if !(len2 > 0.0) {
                    continue;
                }
                let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + (p[2] - a[2]) * d[2]) / len2;
                if (t <= 0.0 && *s == 0) || (t >= 1.0 && *s == last) {
                    continue;
                }
                let t = t.clamp(0.0, 1.0);
                let gap = ((p[0] - a[0] - t * d[0]).powi(2) + (p[1] - a[1] - t * d[1]).powi(2) + (p[2] - a[2] - t * d[2]).powi(2)).sqrt();
                if gap <= reach && near.is_none_or(|(g, _, _)| gap < g) {
                    near = Some((gap, *s, t));
                }
            }
            let Some((rho, s, t)) = near else {
                continue;
            };
            let (Some(a), Some(b), Some(s0), Some(s1)) = (line.get(s), line.get(s + 1), at.get(s), at.get(s + 1)) else {
                continue;
            };
            let along = s0 + t * (s1 - s0);
            let k = stations.partition_point(|x| *x < along);
            let nearest = [k.checked_sub(1), Some(k)].into_iter().flatten().filter(|k| *k < stations.len()).min_by(|x, y| (stations[*x] - along).abs().total_cmp(&(stations[*y] - along).abs()));
            let Some(k) = nearest.filter(|k| (stations[*k] - along).abs() <= slab * 0.5) else {
                continue;
            };
            // Which way round the axis: from a frame square to it, up first.
            let tangent = unit([b[0] - a[0], b[1] - a[1], b[2] - a[2]]).unwrap_or([1.0, 0.0, 0.0]);
            let z = [0.0, 0.0, 1.0];
            let lift = tangent[2];
            let up = unit([z[0] - lift * tangent[0], z[1] - lift * tangent[1], z[2] - lift * tangent[2]]).unwrap_or([1.0, 0.0, 0.0]);
            let side = [tangent[1] * up[2] - tangent[2] * up[1], tangent[2] * up[0] - tangent[0] * up[2], tangent[0] * up[1] - tangent[1] * up[0]];
            let foot = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])];
            let v = [p[0] - foot[0], p[1] - foot[1], p[2] - foot[2]];
            let angle = (v[0] * up[0] + v[1] * up[1] + v[2] * up[2]).atan2(v[0] * side[0] + v[1] * side[1] + v[2] * side[2]).to_degrees().rem_euclid(360.0);
            if let Some(f) = found.get_mut(k) {
                f.0 += 1;
                f.1 = f.1.max(rho - radius);
                f.2 = f.2.max(radius - rho);
                if let Some(bin) = f.3.get_mut(((angle / BIN_DEGREES) as usize).min(bins - 1)) {
                    bin.0 += rho;
                    bin.1 += 1;
                }
            }
        }
        seen += c.world.len() as u64;
        let done = (seen as f64 / total) as f32;
        if done - told >= 0.05 {
            told = done;
            progress(done.min(1.0));
        }
        true
    });
    let width = BIN_DEGREES.to_radians();
    let (mut rows, mut over_line, mut under_line) = (Vec::new(), Vec::new(), Vec::new());
    let (mut most_over, mut most_under, mut sections): (Option<(f64, f64)>, Option<(f64, f64)>, usize) = (None, None, 0);
    for (s, (points, over, under, bins)) in stations.iter().zip(&found) {
        if *points == 0 {
            rows.push(vec![format!("{s:.2}"), "0".into(), String::new(), String::new(), String::new(), String::new()]);
            continue;
        }
        sections += 1;
        let (over, under) = (over.max(0.0), under.max(0.0));
        let (mut over_area, mut under_area) = (0.0, 0.0);
        for (sum, n) in bins.iter().filter(|(_, n)| *n > 0) {
            let mean = sum / f64::from(*n);
            let half_ring = 0.5 * (mean * mean - radius * radius) * width;
            if half_ring > 0.0 {
                over_area += half_ring;
            } else {
                under_area -= half_ring;
            }
        }
        if most_over.is_none_or(|(o, _)| over > o) {
            most_over = Some((over, *s));
        }
        if most_under.is_none_or(|(u, _)| under > u) {
            most_under = Some((under, *s));
        }
        over_line.push([*s, over]);
        under_line.push([*s, under]);
        rows.push(vec![format!("{s:.2}"), points.to_string(), format!("{over:.3}"), format!("{under:.3}"), format!("{over_area:.3}"), format!("{under_area:.3}")]);
    }
    let (Some((over, at_over)), Some((under, at_under))) = (most_over, most_under) else {
        return Err(format!("No point of the cloud lies within {reach} m of {name}'s axis at its sections."));
    };
    let message = format!("{name}: overbreak up to {over:.3} m, underbreak up to {under:.3} m over {sections} sections (the most over at {at_over:.1} m along, the most under at {at_under:.1} m) against a {radius} m radius.");
    let table = Table { title: "Overbreak".into(), columns: ["Station (m)", "Points", "Most over (m)", "Most under (m)", "Area over (m²)", "Area under (m²)"].map(String::from).to_vec(), rows };
    let charts = vec![
        Chart { title: format!("{name}: overbreak along it"), x: "Along".into(), y: "Overbreak".into(), line: over_line, breaks: Vec::new(), dots: Vec::new() },
        Chart { title: format!("{name}: underbreak along it"), x: "Along".into(), y: "Underbreak".into(), line: under_line, breaks: Vec::new(), dots: Vec::new() },
    ];
    Ok(Outcome { message, tables: vec![table], charts, ..Outcome::default() })
}

/// A line's segments by the plan cells within `reach` of them (cells at
/// least twice the reach), and the box they cover; refused past 2 million places.
#[allow(clippy::type_complexity)]
fn segment_places(line: &[[f64; 3]], reach: f64, length: f64) -> Result<(std::collections::HashMap<(i64, i64), Vec<usize>>, [f64; 3], [f64; 3], f64), String> {
    let cell = (2.0 * reach).max(length / 2000.0);
    let mut places: std::collections::HashMap<(i64, i64), Vec<usize>> = std::collections::HashMap::new();
    let mut budget = MOST_PLACES;
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (s, w) in line.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        for k in 0..3 {
            lo[k] = lo[k].min(a[k].min(b[k]) - reach);
            hi[k] = hi[k].max(a[k].max(b[k]) + reach);
        }
        let (x0, x1) = (((a[0].min(b[0]) - reach) / cell).floor(), ((a[0].max(b[0]) + reach) / cell).floor());
        let (y0, y1) = (((a[1].min(b[1]) - reach) / cell).floor(), ((a[1].max(b[1]) + reach) / cell).floor());
        budget -= (x1 - x0 + 1.0) * (y1 - y0 + 1.0);
        if !(budget >= 0.0) {
            return Err("The line is too long for its reach: split it, or look less far.".into());
        }
        for cx in x0 as i64..=x1 as i64 {
            for cy in y0 as i64..=y1 as i64 {
                places.entry((cx, cy)).or_default().push(s);
            }
        }
    }
    Ok((places, lo, hi, cell))
}
