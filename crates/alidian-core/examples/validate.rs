//! How accurate the engine is, on shapes of known volume and on public
//! survey data, through the engine's own code: the octree, Classify, the DTM
//! and the volume. docs/validation-report.md holds the numbers and where the
//! data comes from.
//!
//!   cargo run --release -p alidian-core --example validate -- synthetic
//!   cargo run --release -p alidian-core --example validate -- isprs ~/validate/reference
//!   cargo run --release -p alidian-core --example validate -- dream <classified.las> <dtm.xyz>
//!
//! The public data is downloaded by scripts/validation-data.sh.

use alidian_core::analysis::volume::{volume, Against};
use alidian_core::analysis::{run, Grid, Job, MemoryCloud};
use alidian_core::cloud::Points;
use alidian_core::io::{self, Format, MemSource, OpenOpts};
use alidian_core::octree::{self, BuildOpts, Built};
use std::collections::HashMap;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["synthetic"] => synthetic(),
        ["isprs", dir] => isprs(dir),
        ["dream", las, xyz] => dream(las, xyz),
        _ => fail("usage: validate synthetic | isprs <reference folder> | dream <classified.las> <dtm.xyz>"),
    }
}

fn fail(why: &str) -> ! {
    eprintln!("{why}");
    std::process::exit(1)
}

/// The classification and DTM settings the app starts with.
const CLASSIFY: Job = Job::Classify { cell: 1.0, slope: 0.3, window: 33.0, tolerance: 0.3 };
const FILL: f64 = 10.0;

/// A repeatable spread of numbers in 0..1.
fn noise(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

fn build(points: Vec<[f64; 3]>, class: Option<Vec<u8>>) -> Built {
    let mut src = MemSource::new(points);
    if let Some(class) = class {
        src = src.with_class(class);
    }
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap_or_else(|e| fail(&format!("octree: {e:?}")))
}

fn dtm(built: &Built, cell: f64) -> Grid {
    let job = Job::Dtm { cell, fill: FILL, breaklines: Vec::new() };
    let outcome = run(&job, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap_or_else(|e| fail(&e));
    outcome.grids.into_iter().next().unwrap_or_else(|| fail("the DTM made no grid")).grid
}

/// The class each point ends with after Classify, by its place in the source.
fn classify(points: &[[f64; 3]]) -> Vec<u8> {
    let built = build(points.to_vec(), None);
    let outcome = run(&CLASSIFY, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap_or_else(|e| fail(&e));
    let mut classes = vec![u8::MAX; points.len()];
    for chunk in &built.chunks {
        for (at, i) in chunk.index.iter().enumerate() {
            classes[*i as usize] = chunk.class.get(at).copied().unwrap_or(0);
        }
    }
    for (node, places, new) in outcome.changes.each() {
        for (at, class) in places.iter().zip(new) {
            let i = built.chunks[node as usize].index[*at as usize];
            classes[i as usize] = *class;
        }
    }
    if classes.contains(&u8::MAX) {
        fail("a point was lost between the source and the octree");
    }
    classes
}

/// Height errors: how many, root mean square, mean (signed) and the 95th
/// percentile of their size.
struct Errors {
    n: usize,
    rmse: f64,
    mean: f64,
    p95: f64,
}

fn errors(mut d: Vec<f64>) -> Errors {
    let n = d.len();
    if n == 0 {
        return Errors { n, rmse: f64::NAN, mean: f64::NAN, p95: f64::NAN };
    }
    let mean = d.iter().sum::<f64>() / n as f64;
    let rmse = (d.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt();
    d.iter_mut().for_each(|v| *v = v.abs());
    d.sort_by(f64::total_cmp);
    let p95 = d[((n as f64 * 0.95).ceil() as usize).clamp(1, n) - 1];
    Errors { n, rmse, mean, p95 }
}

// --- 1. Synthetic shapes ------------------------------------------------------

const BASE: f64 = 100.0;

/// A cone stockpile, radius 10 m and 5 m high, on flat ground at 100 m.
fn cone(x: f64, y: f64) -> f64 {
    let d = ((x - 50.0).powi(2) + (y - 50.0).powi(2)).sqrt();
    BASE + (5.0 * (1.0 - d / 10.0)).max(0.0)
}

/// A triangular prism (a berm) on flat ground: 20 m long, 8 m wide at the
/// foot, 3 m high, with upright ends.
fn prism(x: f64, y: f64) -> f64 {
    if (40.0..=60.0).contains(&x) {
        BASE + (3.0 * (1.0 - (y - 50.0).abs() / 4.0)).max(0.0)
    } else {
        BASE
    }
}

fn synthetic() {
    let shapes: [(&str, fn(f64, f64) -> f64, f64); 2] =
        [("cone r 10 m h 5 m", cone, std::f64::consts::PI * 100.0 * 5.0 / 3.0), ("prism 20 x 8 x 3 m", prism, 0.5 * 8.0 * 3.0 * 20.0)];
    // A 30 by 30 m boundary round the shape, its edge on flat ground.
    let polygon = [[35.0, 35.0, BASE], [65.0, 35.0, BASE], [65.0, 65.0, BASE], [35.0, 65.0, BASE]];
    println!("shape\tnoise_m\tcell_m\texact_m3\tmeasured_m3\terror_m3\terror_pct\tunknown_m2\tdtm_rmse_m\tdtm_mean_m\tdtm_p95_m");
    for (name, height, exact) in shapes {
        for noise_m in [0.0, 0.03] {
            // Ground every 0.25 m over 40 by 40 m, a point in the middle of each 0.25 m square.
            let mut seed = 11u64;
            let mut points = Vec::new();
            for i in 0..160 {
                for j in 0..160 {
                    let (x, y) = (30.125 + f64::from(i) * 0.25, 30.125 + f64::from(j) * 0.25);
                    points.push([x, y, height(x, y) + noise_m * (2.0 * noise(&mut seed) - 1.0)]);
                }
            }
            let class = vec![2u8; points.len()];
            let built = build(points, Some(class));
            for cell in [1.0, 0.5, 0.25] {
                let grid = dtm(&built, cell);
                let v = volume(&grid, &polygon, Against::Level(BASE)).unwrap_or_else(|e| fail(&e));
                // Each cell's height against the true surface at its middle.
                let mut d = Vec::new();
                for r in 0..grid.rows {
                    for c in 0..grid.cols {
                        let [x, y] = grid.centre(c, r);
                        if let (Some(z), true) = (grid.get(c, r), (35.0..65.0).contains(&x) && (35.0..65.0).contains(&y)) {
                            d.push(f64::from(z) - height(x, y));
                        }
                    }
                }
                let e = errors(d);
                println!(
                    "{name}\t{noise_m:.2}\t{cell:.2}\t{exact:.3}\t{:.3}\t{:+.3}\t{:+.3}\t{:.2}\t{:.4}\t{:+.4}\t{:.4}",
                    v.net,
                    v.net - exact,
                    100.0 * (v.net - exact) / exact,
                    v.unknown_area + v.off_area,
                    e.rmse,
                    e.mean,
                    e.p95
                );
            }
        }
    }
}

// --- 2. ISPRS filter test -----------------------------------------------------

/// The 15 reference samples of the ISPRS filter test (Sithole and Vosselman
/// 2003): each line "X Y Z label", label 0 for bare earth and 1 for object.
fn isprs(dir: &str) {
    let samples = ["11", "12", "21", "22", "23", "24", "31", "41", "42", "51", "52", "53", "54", "61", "71"];
    println!("sample\tpoints\tground\tobject\ttype1_pct\ttype2_pct\ttotal_pct\tkappa_pct\tseconds");
    let mut sums = [0.0f64; 4];
    for s in samples {
        let path = format!("{dir}/samp{s}.txt");
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        let (mut points, mut labels) = (Vec::new(), Vec::new());
        for line in text.lines() {
            let v: Vec<f64> = line.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            if let [x, y, z, label, ..] = v.as_slice() {
                points.push([*x, *y, *z]);
                labels.push(*label as u8);
            }
        }
        let t = Instant::now();
        let classes = classify(&points);
        let seconds = t.elapsed().as_secs_f64();
        // a: ground kept, b: ground taken for object (Type I),
        // c: object taken for ground (Type II), d: object kept out.
        let (mut a, mut b, mut c, mut d) = (0f64, 0f64, 0f64, 0f64);
        for (label, class) in labels.iter().zip(&classes) {
            match (*label == 0, *class == 2) {
                (true, true) => a += 1.0,
                (true, false) => b += 1.0,
                (false, true) => c += 1.0,
                (false, false) => d += 1.0,
            }
        }
        let n = a + b + c + d;
        let (type1, type2, total) = (100.0 * b / (a + b), 100.0 * c / (c + d), 100.0 * (b + c) / n);
        let (po, pe) = ((a + d) / n, ((a + b) * (a + c) + (c + d) * (b + d)) / (n * n));
        let kappa = 100.0 * (po - pe) / (1.0 - pe);
        for (sum, v) in sums.iter_mut().zip([type1, type2, total, kappa]) {
            *sum += v;
        }
        println!("samp{s}\t{n}\t{}\t{}\t{type1:.2}\t{type2:.2}\t{total:.2}\t{kappa:.2}\t{seconds:.2}", a + b, c + d);
    }
    let k = samples.len() as f64;
    println!("mean\t\t\t\t{:.2}\t{:.2}\t{:.2}\t{:.2}", sums[0] / k, sums[1] / k, sums[2] / k, sums[3] / k);
}

// --- 3. UP DREAM sample: classified LAS against their DTM -----------------------

/// A DTM given as one height per node of a regular grid.
struct Nodes {
    x0: f64,
    y0: f64,
    step: f64,
    cols: usize,
    rows: usize,
    z: Vec<f64>,
}

impl Nodes {
    fn read(path: &str) -> Nodes {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
        let mut all = Vec::new();
        for line in text.lines() {
            let v: Vec<f64> = line.split([',', ' ', '\t', ';']).filter_map(|t| t.trim().parse().ok()).collect();
            if let [x, y, z, ..] = v.as_slice() {
                all.push([*x, *y, *z]);
            }
        }
        if all.is_empty() {
            fail(&format!("{path}: no X Y Z rows"));
        }
        let mut xs: Vec<f64> = all.iter().map(|p| p[0]).collect();
        xs.sort_by(f64::total_cmp);
        xs.dedup();
        let step = xs.windows(2).map(|w| w[1] - w[0]).fold(f64::MAX, f64::min);
        let (x0, y0) = (xs[0], all.iter().map(|p| p[1]).fold(f64::MAX, f64::min));
        let cols = ((xs[xs.len() - 1] - x0) / step).round() as usize + 1;
        let rows = ((all.iter().map(|p| p[1]).fold(f64::MIN, f64::max) - y0) / step).round() as usize + 1;
        let mut z = vec![f64::NAN; cols * rows];
        for p in &all {
            let (c, r) = (((p[0] - x0) / step).round() as usize, ((p[1] - y0) / step).round() as usize);
            z[r * cols + c] = p[2];
        }
        Nodes { x0, y0, step, cols, rows, z }
    }

    /// The height at a place, between the four nearest nodes.
    fn sample(&self, x: f64, y: f64) -> Option<f64> {
        let (fx, fy) = ((x - self.x0) / self.step, (y - self.y0) / self.step);
        let (c, r) = (fx.floor(), fy.floor());
        if c < 0.0 || r < 0.0 || c as usize + 1 >= self.cols || r as usize + 1 >= self.rows {
            return None;
        }
        let (c, r, tx, ty) = (c as usize, r as usize, fx - c, fy - r);
        let z = |c: usize, r: usize| self.z[r * self.cols + c];
        let (a, b, cc, d) = (z(c, r), z(c + 1, r), z(c, r + 1), z(c + 1, r + 1));
        let v = (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (cc * (1.0 - tx) + d * tx) * ty;
        v.is_finite().then_some(v)
    }
}

/// Every point of a LAS file, read by the engine's own reader, in world
/// coordinates with its class.
fn read_las(path: &str) -> (Vec<[f64; 3]>, Vec<u8>) {
    let file = std::fs::File::open(path).unwrap_or_else(|e| fail(&format!("{path}: {e}")));
    let mut src = io::open(Box::new(file), Format::Las, &OpenOpts::default()).unwrap_or_else(|e| fail(&format!("{path}: {e:?}")));
    let origin = src.info().anchor.map(|v| if v.is_finite() { v.floor() } else { 0.0 });
    let (mut pos, mut class) = (Vec::new(), Vec::new());
    let mut batch = Points::default();
    while src.read(origin, 1 << 16, &mut batch).unwrap_or_else(|e| fail(&format!("{path}: {e:?}"))) > 0 {
        for (i, p) in batch.pos.iter().enumerate() {
            pos.push([origin[0] + f64::from(p[0]), origin[1] + f64::from(p[1]), origin[2] + f64::from(p[2])]);
            class.push(batch.class.get(i).copied().unwrap_or(0));
        }
        batch.clear();
    }
    (pos, class)
}

fn dream(las: &str, xyz: &str) {
    let nodes = Nodes::read(xyz);
    let (pos, class) = read_las(las);
    let span = |v: &mut dyn Iterator<Item = f64>| v.fold([f64::MAX, f64::MIN], |s, x| [s[0].min(x), s[1].max(x)]);
    let ground: Vec<[f64; 3]> = pos.iter().zip(&class).filter(|(_, c)| **c == 2).map(|(p, _)| *p).collect();
    let their_z = span(&mut nodes.z.iter().copied().filter(|v| v.is_finite()));
    let x_end = nodes.x0 + (nodes.cols - 1) as f64 * nodes.step;
    let y_end = nodes.y0 + (nodes.rows - 1) as f64 * nodes.step;
    println!("their DTM: {} x {} nodes every {} m, x {:.3}..{:.3}, y {:.3}..{:.3}, z {:.3}..{:.3}", nodes.cols, nodes.rows, nodes.step, nodes.x0, x_end, nodes.y0, y_end, their_z[0], their_z[1]);
    let (lx, ly) = (span(&mut pos.iter().map(|p| p[0])), span(&mut pos.iter().map(|p| p[1])));
    let gz = span(&mut ground.iter().map(|p| p[2]));
    println!("LAS: {} points, {} ground, x {:.3}..{:.3}, y {:.3}..{:.3}, ground z {:.3}..{:.3}", pos.len(), ground.len(), lx[0], lx[1], ly[0], ly[1], gz[0], gz[1]);
    let shared = (lx[1].min(x_end) - lx[0].max(nodes.x0)).max(0.0) * (ly[1].min(y_end) - ly[0].max(nodes.y0)).max(0.0);
    println!("plan overlap: {:.1}% of the LAS tile", 100.0 * shared / ((lx[1] - lx[0]) * (ly[1] - ly[0])));

    // The overlap check: the mean ground height in each node's square metre
    // against their height there, as it is and under a shift in plan.
    let mut cells: HashMap<(i64, i64), (f64, u32)> = HashMap::new();
    for p in &ground {
        let key = (((p[0] - nodes.x0) / nodes.step).round() as i64, ((p[1] - nodes.y0) / nodes.step).round() as i64);
        let e = cells.entry(key).or_insert((0.0, 0));
        e.0 += p[2];
        e.1 += 1;
    }
    let means: Vec<[f64; 3]> = cells.iter().map(|((c, r), (s, n))| [nodes.x0 + *c as f64 * nodes.step, nodes.y0 + *r as f64 * nodes.step, s / f64::from(*n)]).collect();
    let offset = |dx: f64, dy: f64| -> (usize, f64, f64) {
        let d: Vec<f64> = means.iter().filter_map(|m| nodes.sample(m[0] + dx, m[1] + dy).map(|z| m[2] - z)).collect();
        let n = d.len().max(1) as f64;
        let mean = d.iter().sum::<f64>() / n;
        (d.len(), mean, (d.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt())
    };
    let (n0, mean0, sd0) = offset(0.0, 0.0);
    println!("as given: {n0} shared cells, LAS ground minus their DTM: mean {mean0:+.3} m, sd {sd0:.3} m");
    // Whole metres up to 10 m each way, then tenths round the best of them.
    let mut best = (0.0, 0.0, f64::MAX, 0.0);
    for step in [1.0, 0.1] {
        let around = if step == 1.0 { (0.0, 0.0) } else { (best.0, best.1) };
        for i in -10..=10 {
            for j in -10..=10 {
                let (dx, dy) = (around.0 + f64::from(i) * step, around.1 + f64::from(j) * step);
                let (n, mean, sd) = offset(dx, dy);
                if n * 2 > n0 && sd < best.2 {
                    best = (dx, dy, sd, mean);
                }
            }
        }
    }
    println!("best fit: their DTM sampled {:+.1} m east and {:+.1} m north of the LAS: mean {:+.3} m, sd {:.3} m", best.0, best.1, best.3, best.2);
    let same = mean0.abs() <= 0.5 && best.0.hypot(best.1) <= 0.5;
    if !same {
        println!("not the same coordinates: the DTM comparison is skipped");
        return;
    }

    // Alidian's DTM from the file's ground points against theirs, node by node.
    let built = build(pos, Some(class));
    let grid = dtm(&built, nodes.step);
    let mut d = Vec::new();
    for r in 0..nodes.rows {
        for c in 0..nodes.cols {
            let (x, y) = (nodes.x0 + c as f64 * nodes.step, nodes.y0 + r as f64 * nodes.step);
            if let (Some(z), theirs) = (grid.at(x, y), nodes.z[r * nodes.cols + c]) {
                if theirs.is_finite() {
                    d.push(f64::from(z) - theirs);
                }
            }
        }
    }
    let e = errors(d);
    println!("Alidian DTM minus theirs: {} nodes, RMSE {:.3} m, mean {:+.3} m, 95th percentile {:.3} m", e.n, e.rmse, e.mean, e.p95);
}
