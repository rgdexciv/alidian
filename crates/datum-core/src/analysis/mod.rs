//! Analyses over whole clouds, the shared model of the civil blocks: what a
//! job asks for, what it reads (every point of a cloud, in chunks), and what
//! comes back (point updates, grids, tables, a transform, a message).

pub mod grid;
pub mod near;

pub use grid::{Grid, GridStats};
pub use near::Near;

use crate::cloud::Points;

/// A run of a cloud's points as an analysis reads them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chunk {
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
}

/// A cloud held in memory as its index's chunks.
pub struct MemoryCloud<'a> {
    pub origin: [f64; 3],
    pub chunks: &'a [Points],
}

/// A chunk of points made from a stored part.
pub fn chunk_of(origin: [f64; 3], points: &Points) -> Chunk {
    Chunk {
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
        for points in self.chunks {
            if !each(&chunk_of(self.origin, points)) {
                return;
            }
        }
    }
}
