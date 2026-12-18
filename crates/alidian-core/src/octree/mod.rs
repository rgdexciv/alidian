//! The spatial index that makes large clouds drawable.
//!
//! Every node of the tree holds a thinned-out sample of the points inside its
//! cube; the points that did not make the sample live in its children, at
//! twice the density. Drawing a node and all its ancestors therefore shows
//! that region at the node's density, and no point is stored twice.

mod bucket;
mod build;
mod lod;
mod store;

use crate::cloud::Attrs;

pub use bucket::{build_out_of_core, node_key, plan_buckets, Bucket, OutOfCore, Plan, Slot, Upper, BUCKET_LIMIT, CELL_HARD_LIMIT, COUNT_LEVELS, OUT_OF_CORE_ABOVE};
pub use build::{build, BuildOpts, Built};
pub use store::{Blob, ChunkStore, LogStore, MemStore};
pub use lod::{select, select_many, LodView};

/// Marks a missing child.
pub const NONE: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Depth in the tree; the root is 0.
    pub level: u8,
    /// Lowest corner of the node's cube, relative to the scene origin.
    pub min: [f32; 3],
    /// Side of the cube.
    pub size: f32,
    /// Points stored in this node itself.
    pub count: u32,
    /// Index of each child in `Octree::nodes`, or `NONE`. Bit 0 of the slot
    /// number is the upper half in x, bit 1 in y, bit 2 in z.
    pub children: [u32; 8],
}

/// The middle 96% of a cloud's heights and intensities, measured over every
/// point while indexing. Colours are spread over these so a few stray values
/// do not wash them out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spread {
    /// Heights, relative to the origin.
    pub z: [f32; 2],
    pub intensity: [f32; 2],
}

impl Default for Spread {
    fn default() -> Spread {
        Spread { z: [0.0, 1.0], intensity: [0.0, 65535.0] }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Octree {
    /// The root is node 0. Empty for an empty cloud.
    pub nodes: Vec<Node>,
    /// World position that every stored position is relative to.
    pub origin: [f64; 3],
    /// Tight bounds of the points, relative to `origin`.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Distance between neighbouring points in the root's sample.
    pub spacing: f32,
    pub total: u64,
    pub attrs: Attrs,
    pub spread: Spread,
}
