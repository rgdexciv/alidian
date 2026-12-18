//! Building the tree from a point source, in memory.

use super::{Node, Octree, Spread, NONE};
use crate::color;
use crate::cloud::Points;
use crate::io::{IoError, PointSource, SourceInfo};

pub(crate) const BATCH: usize = 1 << 16;
/// Tag for a point that stays in the node being split.
const KEEP: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildOpts {
    /// A node keeps at most one point per cell of a `grid`³ lattice over its cube.
    pub grid: u32,
    /// A node with no more points than this is not split.
    pub max_leaf: u32,
    pub max_depth: u8,
}

impl Default for BuildOpts {
    fn default() -> BuildOpts {
        BuildOpts { grid: 128, max_leaf: 20_000, max_depth: 16 }
    }
}

pub struct Built {
    pub tree: Octree,
    /// The points of each node, in the order of `tree.nodes`.
    pub chunks: Vec<Points>,
    /// What the source reported, including warnings raised while reading.
    pub info: SourceInfo,
}

struct Work {
    node: usize,
    start: usize,
    end: usize,
}

/// Read every point of `src` and index it. `progress` is called with values
/// rising from 0 to 1.
pub fn build(src: &mut dyn PointSource, opts: &BuildOpts, progress: &mut dyn FnMut(f32)) -> Result<Built, IoError> {
    let origin = src.info().anchor.map(|v| if v.is_finite() { v.floor() } else { 0.0 });
    let expected = src.info().count.filter(|n| *n > 0);
    progress(0.0);

    let mut all = Points::default();
    while src.read(origin, BATCH, &mut all)? > 0 {
        if all.len() > u32::MAX as usize {
            return Err(IoError::Unsupported("This cloud has too many points to index in memory.".into()));
        }
        if let Some(total) = expected {
            progress((all.len() as f32 / total as f32).min(1.0) * 0.5);
        }
    }
    let info = src.info().clone();
    let n = all.len();
    let attrs = all.attrs();
    if n == 0 {
        progress(1.0);
        let tree = Octree { nodes: Vec::new(), origin, min: [0.0; 3], max: [0.0; 3], spacing: 0.0, total: 0, attrs, spread: Spread::default() };
        return Ok(Built { tree, chunks: Vec::new(), info });
    }

    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    grow(&mut lo, &mut hi, &all.pos);
    let spread = measure(&all);
    let (root_min, size) = root_cube(lo, hi);
    let (nodes, chunks) = index(&all, root_min, size, 0, opts, &mut |value| progress(0.5 + 0.5 * value));
    progress(1.0);

    let tree = Octree { nodes, origin, min: lo, max: hi, spacing: size / grid_of(opts) as f32, total: n as u64, attrs, spread };
    Ok(Built { tree, chunks, info })
}

/// The lattice size the options ask for, within what the indexer takes.
pub(crate) fn grid_of(opts: &BuildOpts) -> u32 {
    opts.grid.clamp(2, 256)
}

/// Widen `lo`..`hi` to take in every position.
pub(crate) fn grow(lo: &mut [f32; 3], hi: &mut [f32; 3], pos: &[[f32; 3]]) {
    for p in pos {
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
}

/// A cube around the data, a hair larger so points on the far faces are
/// inside. A single point still gets a cube to live in.
pub(crate) fn root_cube(lo: [f32; 3], hi: [f32; 3]) -> ([f32; 3], f32) {
    let extent = (0..3).map(|a| hi[a] - lo[a]).fold(0.0_f32, f32::max);
    let size = if extent > 0.0 { extent * 1.0001 } else { 1.0 };
    ([0, 1, 2].map(|a| (lo[a] + hi[a]) * 0.5 - size * 0.5), size)
}

/// Sort `all` into a tree under a cube at depth `level`: every node keeps the
/// first point in each cell of a lattice over its cube, and the rest go down
/// to its children. Returns the nodes, root first and every child after its
/// parent, and the points of each.
pub(crate) fn index(all: &Points, root_min: [f32; 3], size: f32, level: u8, opts: &BuildOpts, progress: &mut dyn FnMut(f32)) -> (Vec<Node>, Vec<Points>) {
    let grid = grid_of(opts);
    let max_leaf = opts.max_leaf.max(1) as usize;
    let max_depth = opts.max_depth.min(24);
    let n = all.len();
    let mut nodes = vec![Node { level, min: root_min, size, count: 0, children: [NONE; 8] }];
    // Where each node's own points start in `order`.
    let mut firsts = vec![0usize];
    let mut order: Vec<u32> = (0..n as u32).collect();
    let mut stack = vec![Work { node: 0, start: 0, end: n }];

    let cells = (grid as usize).pow(3);
    let mut occupied = vec![0u64; cells.div_ceil(64)];
    let mut touched: Vec<u32> = Vec::new();
    let mut tags: Vec<u8> = Vec::new();
    let mut temp: Vec<u32> = Vec::new();
    let mut placed = 0usize;

    while let Some(work) = stack.pop() {
        let len = work.end - work.start;
        let (level, min, size) = (nodes[work.node].level, nodes[work.node].min, nodes[work.node].size);
        firsts[work.node] = work.start;
        if len <= max_leaf || level >= max_depth {
            nodes[work.node].count = len as u32;
            placed += len;
            continue;
        }

        // Decide for every point whether it stays here (first into its grid
        // cell) or goes down to one of the eight children.
        let half = size * 0.5;
        let mid = [min[0] + half, min[1] + half, min[2] + half];
        let mut counts = [0usize; 9];
        tags.clear();
        for &i in &order[work.start..work.end] {
            let p = all.pos[i as usize];
            let cell = [0, 1, 2].map(|a| (((p[a] - min[a]) / size * grid as f32) as u32).min(grid - 1) as usize);
            let bit = cell[0] + grid as usize * (cell[1] + grid as usize * cell[2]);
            let (word, mask) = (bit >> 6, 1u64 << (bit & 63));
            let tag = if occupied[word] & mask == 0 {
                occupied[word] |= mask;
                touched.push(word as u32);
                KEEP
            } else {
                usize::from(p[0] >= mid[0]) | usize::from(p[1] >= mid[1]) << 1 | usize::from(p[2] >= mid[2]) << 2
            };
            tags.push(tag as u8);
            counts[tag] += 1;
        }
        for word in touched.drain(..) {
            occupied[word as usize] = 0;
        }

        // Reorder this node's stretch of `order`: kept points, then each child's.
        let mut starts = [0usize; 9];
        let mut at = counts[KEEP];
        for octant in 0..8 {
            starts[octant] = at;
            at += counts[octant];
        }
        let mut cursor = starts;
        temp.clear();
        temp.resize(len, 0);
        for (k, &i) in order[work.start..work.end].iter().enumerate() {
            let tag = usize::from(tags[k]);
            temp[cursor[tag]] = i;
            cursor[tag] += 1;
        }
        order[work.start..work.end].copy_from_slice(&temp);

        nodes[work.node].count = counts[KEEP] as u32;
        placed += counts[KEEP];
        for octant in 0..8 {
            if counts[octant] == 0 {
                continue;
            }
            let child = nodes.len();
            let child_min = [0, 1, 2].map(|a| if octant >> a & 1 == 1 { mid[a] } else { min[a] });
            nodes.push(Node { level: level + 1, min: child_min, size: half, count: 0, children: [NONE; 8] });
            firsts.push(0);
            nodes[work.node].children[octant] = child as u32;
            let start = work.start + starts[octant];
            stack.push(Work { node: child, start, end: start + counts[octant] });
        }
        progress(0.8 * placed as f32 / n.max(1) as f32);
    }

    let mut chunks = Vec::with_capacity(nodes.len());
    for (k, node) in nodes.iter().enumerate() {
        let mut chunk = Points::default();
        chunk.pos.reserve_exact(node.count as usize);
        chunk.index.reserve_exact(node.count as usize);
        for &i in &order[firsts[k]..firsts[k] + node.count as usize] {
            chunk.push_from(&all, i as usize);
        }
        chunks.push(chunk);
        if k % 256 == 255 {
            progress((0.8 + 0.2 * (k + 1) as f32 / nodes.len() as f32).min(1.0));
        }
    }
    (nodes, chunks)
}

/// The typical heights and intensities of a cloud.
fn measure(all: &Points) -> Spread {
    let mut heights: Vec<f32> = all.pos.iter().map(|p| p[2]).collect();
    let z = color::percentile_range(&mut heights);
    drop(heights);
    let mut spread = Spread { z: [z.0, z.1], ..Spread::default() };
    if !all.intensity.is_empty() {
        // Intensity has 65536 possible values: count them all.
        let mut counts = vec![0u32; 1 << 16];
        for &v in &all.intensity {
            counts[usize::from(v)] += 1;
        }
        if let Some(range) = middle_of(&counts) {
            spread.intensity = range;
        }
    }
    spread
}

/// The middle 96% of values counted into bins numbered by value: from the
/// bin holding the 2nd percentile to the one holding the 98th. `None` when
/// nothing was counted.
pub(crate) fn middle_of(counts: &[u32]) -> Option<[f32; 2]> {
    let n: u64 = counts.iter().map(|&c| u64::from(c)).sum();
    if n == 0 {
        return None;
    }
    let at = |rank: u64| {
        let mut seen = 0u64;
        counts.iter().position(|&c| {
            seen += u64::from(c);
            seen > rank
        })
    };
    let (lo, hi) = (at(n * 2 / 100)?, at((n * 98 / 100).min(n - 1))?);
    Some(if hi > lo { [lo as f32, hi as f32] } else { [lo as f32 - 0.5, lo as f32 + 0.5] })
}
