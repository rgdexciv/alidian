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
fn least_axis(m: [[f64; 3]; 3], l: f64) -> Option<[f64; 3]> {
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

/// The plane fitted to a cloud's points inside a polygon (noise left out):
/// through their middle, square to the way they spread least. Gives the
/// plane and how many points it was fitted to.
pub fn fit_plane(cloud: &dyn Cloud, polygon: &[[f64; 2]]) -> Result<(Reference, usize), String> {
    if polygon.len() < 3 || polygon.iter().flatten().any(|v| !v.is_finite()) {
        return Err("A plane is fitted inside a polygon of three corners or more.".into());
    }
    let ring: Vec<[f64; 3]> = polygon.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let (mut lo, mut hi) = ([f64::MAX, f64::MAX, f64::MIN], [f64::MIN, f64::MIN, f64::MAX]);
    for p in polygon {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    // Sums taken from the first point found, so far-off coordinates keep their precision.
    let mut base: Option<[f64; 3]> = None;
    let (mut n, mut s, mut ss) = (0usize, [0.0f64; 3], [[0.0f64; 3]; 3]);
    cloud.each_in(lo, hi, &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(w[0], w[1], &ring) {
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
    Ok((Reference::Plane { at: [b[0] + mean[0], b[1] + mean[1], b[2] + mean[2]], normal }, n))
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
pub fn deviation(cloud: &dyn Cloud, against: &Reference, tolerance: f64, surface: Option<&Grid>, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if !(LEAST_TOLERANCE..=MOST_TOLERANCE).contains(&tolerance) {
        return Err(format!("A tolerance is between {LEAST_TOLERANCE} m and {MOST_TOLERANCE} m."));
    }
    if let Some(g) = surface {
        g.check()?;
    }
    let (reference, fitted) = match against {
        Reference::Fit { polygon } => {
            let (plane, n) = fit_plane(cloud, polygon)?;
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

/// The lean of a column of points in a box (noise left out): the middle of
/// each 0.25 m slice up its height, the line that best fits those middles,
/// its tilt from upright (degrees, and as 1 in n), which way it leans
/// (clockwise from north), and how far its top stands off its bottom.
pub fn verticality(cloud: &dyn Cloud, name: &str, center: [f64; 3], size: [f64; 3], yaw: f64, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    if !center.iter().chain(&size).all(|v| v.is_finite()) || !yaw.is_finite() || size.iter().any(|v| *v <= 0.0 || *v > MOST_BOX_SIDE) {
        return Err(format!("A box is from a millimetre to {MOST_BOX_SIDE} m a side."));
    }
    let reach = 0.5 * (size[0] * size[0] + size[1] * size[1]).sqrt();
    let lo = [center[0] - reach, center[1] - reach, center[2] - size[2] * 0.5];
    let hi = [center[0] + reach, center[1] + reach, center[2] + size[2] * 0.5];
    let slices = ((size[2] / SLICE).ceil() as usize).max(1);
    // Each slice: its points' sums of x, y and z (from the box's middle) and their count.
    let mut sums = vec![[0.0f64; 4]; slices];
    let (mut n, mut low, mut high) = (0usize, f64::INFINITY, f64::NEG_INFINITY);
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in(lo, hi, &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !in_box(*w, center, size, yaw) {
                continue;
            }
            let k = (((w[2] - lo[2]) / SLICE).floor().max(0.0) as usize).min(slices - 1);
            if let Some(s) = sums.get_mut(k) {
                s[0] += w[0] - center[0];
                s[1] += w[1] - center[1];
                s[2] += w[2] - center[2];
                s[3] += 1.0;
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
    let middles: Vec<[f64; 3]> = sums.iter().filter(|s| s[3] >= 3.0).map(|s| [s[0] / s[3], s[1] / s[3], s[2] / s[3]]).collect();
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
    let message = if upright {
        format!("{name} stands upright: no lean measured over {height:.2} m.")
    } else {
        format!("{name} leans {tilt:.3}° (1 in {:.0}) toward {toward:.0}° from north: its top stands {:.0} mm off its bottom over {height:.2} m.", 1.0 / lean, offset * 1000.0)
    };
    let rows = vec![
        vec!["Points".to_string(), n.to_string()],
        vec!["Height".to_string(), format!("{height:.3} m")],
        vec!["Slices".to_string(), format!("{} of {SLICE} m", middles.len())],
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

/// The F-number of a set of readings (in inches): \`k\` / (3 σ + |mean|).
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

/// A floor inside a polygon: the plane fitted to its points, their
/// deviations from it, and its F-numbers (ASTM E1155): flatness FF from the
/// change between successive one-foot slopes, levelness FL from ten-foot
/// differences in height, read every foot along lines 3 m apart both ways.
pub fn flatness(cloud: &dyn Cloud, name: &str, polygon: &[[f64; 2]], progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    let (plane, fitted) = fit_plane(cloud, polygon)?;
    let Reference::Plane { at, normal } = plane else {
        return Err("The floor gives no plane.".into());
    };
    let n = unit(normal).ok_or("The floor gives no plane.")?;
    if n[2].abs() < 0.5 {
        return Err("The points in the polygon are not a floor: their plane stands more than 60° from level.".into());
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
        return Err(format!("A floor is measured within {MOST_FLOOR_SIDE} m a side: draw a smaller polygon."));
    }
    let cell = FLOOR_CELL.max(((hi[0] - lo[0]) * (hi[1] - lo[1]) / MOST_FLOOR_CELLS).sqrt());
    let mut heights = Grid::new(lo, hi, cell)?;
    let mut sums = vec![(0.0f64, 0u32); heights.values.len()];
    let (mut count, mut mean, mut m2, mut lowest, mut highest) = (0u64, 0.0f64, 0.0f64, f64::INFINITY, f64::NEG_INFINITY);
    let total = cloud.count().max(1) as f64;
    let (mut seen, mut told) = (0u64, 0.0f32);
    cloud.each_in([lo[0], lo[1], f64::MIN], [hi[0], hi[1], f64::MAX], &mut |c| {
        for (i, w) in c.world.iter().enumerate() {
            if is_noise(c.class.get(i).copied()) || !inside(w[0], w[1], &ring) {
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
                    s.1 += 1;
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
    for (v, (sum, k)) in heights.values.iter_mut().zip(&sums) {
        *v = if *k > 0 { (sum / f64::from(*k)) as f32 } else { f32::NAN };
    }
    // Readings every foot along lines both ways (the plane's height there,
    // and the deviation in height); a run breaks where the floor does.
    let inch = |m: f64| m / 0.0254;
    let plane_at = |x: f64, y: f64| at[2] - (n[0] * (x - at[0]) + n[1] * (y - at[1])) / n[2];
    let (mut ff_lines, mut fl_lines, mut lines, mut readings) = (Vec::new(), Vec::new(), 0usize, 0usize);
    for along_x in [true, false] {
        let (a, b) = if along_x { (1, 0) } else { (0, 1) };
        let mut across = lo[a] + LINE_GAP * 0.5;
        while across < hi[a] {
            let mut runs: Vec<Vec<f64>> = vec![Vec::new()];
            let mut t = lo[b];
            while t <= hi[b] {
                let (x, y) = if along_x { (t, across) } else { (across, t) };
                let reading = inside(x, y, &ring).then(|| heights.sample(x, y)).flatten();
                match (reading, runs.last_mut()) {
                    (Some(d), Some(run)) => run.push(plane_at(x, y) + f64::from(d) / n[2]),
                    (None, Some(run)) if !run.is_empty() => runs.push(Vec::new()),
                    _ => {}
                }
                t += FOOT;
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
            across += LINE_GAP;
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
    let message = format!("{name}: FF {}, {fl_words}; σ {} from its plane, range {}, over {count} points on {lines} sample lines.", f_number(ff), mm(spread), mm(range));
    let rows = vec![
        vec!["Points".to_string(), count.to_string()],
        vec!["Plane fitted to".to_string(), format!("{fitted} points")],
        vec!["Plane from level".to_string(), format!("{:.3}°", tilt(n))],
        vec!["Mean deviation".to_string(), format!("{:+.1} mm", mean * 1000.0)],
        vec!["Standard deviation".to_string(), mm(spread)],
        vec!["Lowest".to_string(), format!("{:+.1} mm", lowest * 1000.0)],
        vec!["Highest".to_string(), format!("{:+.1} mm", highest * 1000.0)],
        vec!["Range".to_string(), mm(range)],
        vec!["FF".to_string(), f_number(ff)],
        vec!["FL".to_string(), f_number(fl)],
        vec!["Sample lines".to_string(), lines.to_string()],
        vec!["Readings".to_string(), readings.to_string()],
    ];
    let table = Table { title: "Flatness".into(), columns: vec!["Measure".into(), "Value".into()], rows };
    Ok(Outcome { message, tables: vec![table], ..Outcome::default() })
}
