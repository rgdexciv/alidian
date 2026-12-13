//! Analyses over whole clouds, the shared model of the civil blocks: what a
//! job asks for, what it reads (every point of a cloud, in chunks), and what
//! comes back (point updates, grids, tables, a transform, a message).

pub mod grid;
pub mod near;
pub mod session;

pub use grid::{Grid, GridStats};
pub use near::Near;

use crate::cloud::Points;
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
        }
    }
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

pub mod denoise;
