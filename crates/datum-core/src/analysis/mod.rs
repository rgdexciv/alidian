//! Analyses over whole clouds, the shared model of the civil blocks: what a
//! job asks for, what it reads (every point of a cloud, in chunks), and what
//! comes back (point updates, grids, tables, a transform, a message).

pub mod grid;
pub mod near;
pub mod session;

pub use grid::{Grid, GridStats};
pub use near::Near;

use crate::cloud::Points;
use glam::DVec3;
use crate::octree::Octree;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A run of a cloud's points as an analysis reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
    /// The part of the cloud it is.
    pub node: u32,
    /// World coordinates.
    pub world: Vec<[f64; 3]>,
    pub class: Vec<u8>,
    pub intensity: Vec<u16>,
    pub rgb: Vec<[u8; 3]>,
    /// Each point's place in its source, counting from zero.
    pub index: Vec<u32>,
}

/// Every point of a cloud, handed over a chunk at a time.
pub trait Cloud {
    /// How many points the cloud has.
    fn count(&self) -> u64;
    /// Hand each chunk to `each`; stops early when it returns false.
    fn each(&self, each: &mut dyn FnMut(&Chunk) -> bool);
    /// Hand over the chunks that may hold points within the box `lo`..`hi`
    /// (more may come: the caller keeps to the box).
    fn each_in(&self, _lo: [f64; 3], _hi: [f64; 3], each: &mut dyn FnMut(&Chunk) -> bool) {
        self.each(each);
    }
    /// The cloud's box in world coordinates; `None` when it has no points.
    fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        self.each(&mut |c| {
            for w in &c.world {
                for k in 0..3 {
                    lo[k] = lo[k].min(w[k]);
                    hi[k] = hi[k].max(w[k]);
                }
            }
            true
        });
        (lo[0] <= hi[0]).then_some((lo, hi))
    }
}

/// A cloud held in memory as its index's chunks, with its tree when known
/// (so a region is read part by part, not whole).
pub struct MemoryCloud<'a> {
    pub origin: [f64; 3],
    pub chunks: &'a [Points],
    pub tree: Option<&'a Octree>,
}

impl<'a> MemoryCloud<'a> {
    pub fn new(tree: &'a Octree, chunks: &'a [Points]) -> MemoryCloud<'a> {
        MemoryCloud { origin: tree.origin, chunks, tree: Some(tree) }
    }
}

/// Whether a part's cube (relative to `origin`) meets a box in world coordinates.
pub fn part_meets(origin: [f64; 3], node: &crate::octree::Node, lo: [f64; 3], hi: [f64; 3]) -> bool {
    (0..3).all(|k| {
        let a = origin[k] + f64::from(node.min[k]);
        let b = a + f64::from(node.size);
        a <= hi[k] && b >= lo[k]
    })
}

/// A chunk of points made from a stored part.
pub fn chunk_of(origin: [f64; 3], node: u32, points: &Points) -> Chunk {
    Chunk {
        node,
        world: points.pos.iter().map(|p| [origin[0] + f64::from(p[0]), origin[1] + f64::from(p[1]), origin[2] + f64::from(p[2])]).collect(),
        class: points.class.clone(),
        intensity: points.intensity.clone(),
        rgb: points.rgb.clone(),
        index: points.index.clone(),
    }
}

impl Cloud for MemoryCloud<'_> {
    fn count(&self) -> u64 {
        self.chunks.iter().map(|c| c.len() as u64).sum()
    }

    fn each(&self, each: &mut dyn FnMut(&Chunk) -> bool) {
        for (node, points) in self.chunks.iter().enumerate() {
            if !each(&chunk_of(self.origin, node as u32, points)) {
                return;
            }
        }
    }

    fn each_in(&self, lo: [f64; 3], hi: [f64; 3], each: &mut dyn FnMut(&Chunk) -> bool) {
        for (node, points) in self.chunks.iter().enumerate() {
            let meets = self.tree.and_then(|t| t.nodes.get(node)).is_none_or(|n| part_meets(self.origin, n, lo, hi));
            if meets && !points.pos.is_empty() && !each(&chunk_of(self.origin, node as u32, points)) {
                return;
            }
        }
    }

    fn bounds(&self) -> Option<([f64; 3], [f64; 3])> {
        match self.tree {
            Some(t) if t.total > 0 => Some(([0, 1, 2].map(|k| t.origin[k] + f64::from(t.min[k])), [0, 1, 2].map(|k| t.origin[k] + f64::from(t.max[k])))),
            Some(_) => None,
            None => {
                let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
                self.each(&mut |c| {
                    for w in &c.world {
                        for k in 0..3 {
                            lo[k] = lo[k].min(w[k]);
                            hi[k] = hi[k].max(w[k]);
                        }
                    }
                    true
                });
                (lo[0] <= hi[0]).then_some((lo, hi))
            }
        }
    }
}

/// Analyses that look at neighbours work a tile of the plan at a time, this wide in metres.
pub(crate) const TILE: f64 = 25.0;

/// The points of one tile and its margin: where each is, and which are the tile's own.
pub(crate) struct Tile {
    pub world: Vec<DVec3>,
    /// Part and place of each point.
    pub at: Vec<(u32, u32)>,
    /// Whether the point is the tile's own, not its margin's.
    pub own: Vec<bool>,
    pub class: Vec<u8>,
}

/// The points of a tile of the plan (`lo`..`hi`) and of a margin round it.
pub(crate) fn gather(cloud: &dyn Cloud, lo: [f64; 2], hi: [f64; 2], margin: f64) -> Tile {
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

/// The tiles covering a box in plan: each tile's lowest and highest corner;
/// the last row and column reach past the far edge, so every point is some
/// tile's own.
pub(crate) fn tiles(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 2], [f64; 2])> {
    let cols = (((hi[0] - lo[0]) / TILE).ceil() as usize).clamp(1, 4096);
    let rows = (((hi[1] - lo[1]) / TILE).ceil() as usize).clamp(1, 4096);
    let mut out = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            let (x0, y0) = (lo[0] + c as f64 * TILE, lo[1] + r as f64 * TILE);
            let x1 = if c + 1 == cols { hi[0] + 1.0 } else { x0 + TILE };
            let y1 = if r + 1 == rows { hi[1] + 1.0 } else { y0 + TILE };
            out.push(([x0, y0], [x1, y1]));
        }
    }
    out
}

/// An analysis to run over a whole cloud, with its settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Job {
    /// How many points each class has.
    Summary,
    /// Points far from their neighbours become low noise (class 7).
    Denoise {
        /// Neighbours each point is measured against.
        #[serde(default = "eight")]
        k: usize,
        /// How many standard deviations past the mean is noise.
        #[serde(default = "two_and_a_half")]
        sigma: f64,
        /// Points with fewer than two neighbours this close are noise, in metres.
        #[serde(default = "one")]
        radius: f64,
    },
    /// Put back the points a change the worker keeps under `id` replaced.
    Undo { id: u32 },
    /// Ground by a progressive morphological filter, then vegetation by
    /// height above it and buildings by their flat shapes.
    /// One point a voxel of the cloud, for another cloud to register onto.
    Sample {
        #[serde(default = "half")]
        voxel: f64,
        #[serde(default = "most_sample")]
        most: usize,
    },
    /// The move that brings this cloud onto another, whose sample is `fixed`.
    Register {
        #[serde(default)]
        fixed: Vec<[f64; 3]>,
        #[serde(default = "half")]
        voxel: f64,
    },
    /// Move the cloud: its worker builds its index again (column-major 4x4).
    Move { transform: [f64; 16] },
    /// A move solved from control points (with scale, or a turn and shift only).
    Georef { scale: bool },
    /// A DTM from the ground points, with drawn breaklines burned in and
    /// gaps filled up to `fill` metres.
    Dtm {
        #[serde(default = "one")]
        cell: f64,
        #[serde(default = "ten")]
        fill: f64,
        #[serde(default)]
        breaklines: Vec<Vec<[f64; 3]>>,
    },
    /// A DSM: the highest point a cell, noise left out.
    Dsm {
        #[serde(default = "one")]
        cell: f64,
    },
    /// Colour each point from an orthophoto: the image the page hands the
    /// worker, placed by its world file's six numbers.
    Colour { world: [f64; 6], image: String },
    Classify {
        /// The ground grid's cell, in metres.
        #[serde(default = "one")]
        cell: f64,
        /// How steep the ground may be, as rise over run.
        #[serde(default = "three_tenths")]
        slope: f64,
        /// The widest window the filter opens with, in metres (wider than the largest building).
        #[serde(default = "thirty_three")]
        window: f64,
        /// Points this close above the ground are ground, in metres.
        #[serde(default = "three_tenths")]
        tolerance: f64,
    },
}

fn ten() -> f64 {
    10.0
}

fn half() -> f64 {
    0.5
}

fn most_sample() -> usize {
    register::MOST_SAMPLE
}

fn three_tenths() -> f64 {
    0.3
}

fn thirty_three() -> f64 {
    33.0
}

fn eight() -> usize {
    8
}

fn two_and_a_half() -> f64 {
    2.5
}

fn one() -> f64 {
    1.0
}

impl Job {
    pub fn title(&self) -> &'static str {
        match self {
            Job::Summary => "Points by class",
            Job::Denoise { .. } => "Denoise",
            Job::Undo { .. } => "Undo",
            Job::Classify { .. } => "Classify",
            Job::Sample { .. } => "Sample",
            Job::Register { .. } => "Registration",
            Job::Move { .. } => "Move",
            Job::Georef { .. } => "Georeference",
            Job::Colour { .. } => "Colour",
            Job::Dtm { .. } => "DTM",
            Job::Dsm { .. } => "DSM",
        }
    }

    /// The job as a result keeps it: without the other cloud's points.
    pub fn light(&self) -> Job {
        match self {
            Job::Register { voxel, .. } => Job::Register { fixed: Vec::new(), voxel: *voxel },
            other => other.clone(),
        }
    }
}

/// A grid an analysis made, with its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NamedGrid {
    pub name: String,
    pub grid: Grid,
}

/// A table of results, as text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// What an analysis gives back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    pub message: String,
    /// The parts of the cloud whose points changed.
    pub changed: Vec<u32>,
    /// How many points changed.
    pub updated: u64,
    /// The number the worker keeps the change under, to undo it.
    pub undo: Option<u32>,
    pub tables: Vec<Table>,
    /// A move to apply to the cloud (column-major 4x4), when the analysis finds one.
    pub transform: Option<[f64; 16]>,
    /// The cloud has classes now, where it had none.
    pub classes_added: bool,
    /// The cloud has colours now, where it had none.
    pub colours_added: bool,
    /// A sample of the cloud's points, for another cloud's registration.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f64; 3]>,
    /// Grids the analysis made (a DTM, a DSM).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grids: Vec<NamedGrid>,
    /// New classes: part, place in the part, class. Applied by the worker, not sent.
    #[serde(skip)]
    pub classes: Vec<(u32, u32, u8)>,
}

/// The ASPRS name of a LAS class.
pub fn class_name(class: u8) -> String {
    let name = match class {
        0 => "Never classified",
        1 => "Unclassified",
        2 => "Ground",
        3 => "Low vegetation",
        4 => "Medium vegetation",
        5 => "High vegetation",
        6 => "Building",
        7 => "Low noise",
        9 => "Water",
        10 => "Rail",
        11 => "Road surface",
        13 => "Wire guard",
        14 => "Wire conductor",
        15 => "Transmission tower",
        16 => "Wire connector",
        17 => "Bridge deck",
        18 => "High noise",
        _ => return format!("{class} Class {class}"),
    };
    format!("{class} {name}")
}

/// Run an analysis over a cloud. Point changes come back in `Outcome::classes`
/// for the cloud's owner to write.
pub fn run(job: &Job, cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Result<Outcome, String> {
    match job {
        Job::Summary => Ok(summary(cloud, progress)),
        Job::Denoise { k, sigma, radius } => denoise::denoise(cloud, *k, *sigma, *radius, progress),
        Job::Undo { .. } => Err("Undoing a change is done by the cloud's worker, which keeps it.".into()),
        Job::Classify { cell, slope, window, tolerance } => classify::classify(cloud, *cell, *slope, *window, *tolerance, progress),
        Job::Sample { voxel, most } => register::sample_job(cloud, *voxel, *most, progress),
        Job::Register { fixed, voxel } => register::register(cloud, fixed, *voxel, progress),
        Job::Move { .. } => Err("Moving a cloud is done by its worker, which builds its index again.".into()),
        Job::Georef { .. } => Err("Georeferencing is solved from control points, not run over the cloud.".into()),
        Job::Colour { .. } => Err("Colouring needs its image, which the cloud's worker is handed.".into()),
        Job::Dtm { cell, fill, breaklines } => terrain::dtm(cloud, *cell, *fill, breaklines, progress),
        Job::Dsm { cell } => terrain::dsm(cloud, *cell, progress),
    }
}

fn summary(cloud: &dyn Cloud, progress: &mut dyn FnMut(f32)) -> Outcome {
    let total = cloud.count().max(1);
    let mut counts: BTreeMap<u8, u64> = BTreeMap::new();
    let mut seen = 0u64;
    cloud.each(&mut |c| {
        for i in 0..c.world.len() {
            *counts.entry(c.class.get(i).copied().unwrap_or(0)).or_default() += 1;
        }
        seen += c.world.len() as u64;
        progress((seen as f32 / total as f32).min(1.0));
        true
    });
    let rows = counts.iter().map(|(class, n)| vec![class_name(*class), n.to_string(), format!("{:.1}%", *n as f64 * 100.0 / seen.max(1) as f64)]).collect();
    Outcome { message: format!("{seen} points in {} classes.", counts.len()), tables: vec![Table { title: "Points by class".into(), columns: vec!["Class".into(), "Points".into(), "Share".into()], rows }], ..Outcome::default() }
}

pub mod classify;
pub mod colour;
pub mod denoise;
pub mod georef;
pub mod panels;
pub mod register;
pub mod surface;
pub mod terrain;
