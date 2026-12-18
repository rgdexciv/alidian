//! Indexing clouds too large for memory. The source is read three times: the
//! first read finds the bounds, the second counts points on a 64³ grid, and
//! the third sorts every point into a bucket of neighbouring cells, small
//! enough to index in memory. Each bucket becomes a subtree; the levels above
//! the buckets take their samples from the roots below them. The result has
//! the same form as `build`: the same tree, and the points of every node,
//! stored as `n{id}` in the same encoding the view loads.

use super::build::{grid_of, grow, index, middle_of, root_cube, BATCH};
use super::store::ChunkStore;
use super::{BuildOpts, Node, Octree, Spread, NONE};
use crate::cloud::{Attrs, Points};
use crate::io::{IoError, PointSource, SourceInfo};
use crate::scene::{decode_node, encode_node};

/// Clouds with more points than this are indexed out of core.
pub const OUT_OF_CORE_ABOVE: u64 = 20_000_000;
/// The most points a bucket is given, so that one fits in memory.
pub const BUCKET_LIMIT: u64 = 2_000_000;
/// A single grid cell is never split, so it can hold more than the limit;
/// past this many points it would not fit in memory either.
pub const CELL_HARD_LIMIT: u64 = 8_000_000;
/// Depth of the counting grid: 2⁶ = 64 cells a side.
pub const COUNT_LEVELS: u8 = 6;
const SIDE: usize = 1 << COUNT_LEVELS;
/// Points a bucket gathers in memory before they are written out.
const FLUSH: usize = 16_384;
/// Bins of the height histogram the colour spread is read from.
const HEIGHT_BINS: usize = 1 << 16;

/// The store key of a node's points.
pub fn node_key(id: u32) -> String {
    format!("n{id}")
}

fn bucket_key(k: usize) -> String {
    format!("b{k}")
}

fn root_key(k: usize) -> String {
    format!("r{k}")
}

/// A block of grid cells indexed as one: at `level`, `cell` counts blocks of
/// 2^(6 - level) cells a side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bucket {
    pub level: u8,
    pub cell: [u32; 3],
    pub count: u64,
}

/// What sits in one octant of a block above the buckets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Empty,
    Upper(usize),
    Bucket(usize),
}

/// A block too full to be one bucket: it becomes a node of its own whose
/// eight halves are buckets or further blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upper {
    pub level: u8,
    pub cell: [u32; 3],
    pub children: [Slot; 8],
}

/// Blocks above the buckets in the order the tree numbers them (every block
/// before its halves), and the buckets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub uppers: Vec<Upper>,
    pub buckets: Vec<Bucket>,
}

/// Group the cells of the 64³ counting grid into buckets of at most `limit`
/// points: a block whole when it fits, otherwise its eight halves in turn. A
/// single cell is never split, so it alone may hold more than the limit.
pub fn plan_buckets(counts: &[u32], limit: u64) -> Plan {
    let levels = usize::from(COUNT_LEVELS);
    let mut pyramid: Vec<Vec<u64>> = vec![Vec::new(); levels + 1];
    pyramid[levels] = (0..SIDE.pow(3)).map(|i| counts.get(i).map_or(0, |&c| u64::from(c))).collect();
    for level in (0..levels).rev() {
        let side = 1usize << level;
        let finer = &pyramid[level + 1];
        let mut sums = vec![0u64; side.pow(3)];
        for z in 0..side {
            for y in 0..side {
                for x in 0..side {
                    sums[x + side * (y + side * z)] = (0..8).map(|o| finer[(2 * x + (o & 1)) + 2 * side * ((2 * y + (o >> 1 & 1)) + 2 * side * (2 * z + (o >> 2 & 1)))]).sum();
                }
            }
        }
        pyramid[level] = sums;
    }
    let mut plan = Plan::default();
    visit(&pyramid, 0, [0; 3], limit.max(1), &mut plan);
    plan
}

fn visit(pyramid: &[Vec<u64>], level: u8, cell: [u32; 3], limit: u64, plan: &mut Plan) -> Slot {
    let side = 1usize << level;
    let count = pyramid[usize::from(level)][cell[0] as usize + side * (cell[1] as usize + side * cell[2] as usize)];
    if count == 0 {
        return Slot::Empty;
    }
    if count <= limit || level == COUNT_LEVELS {
        plan.buckets.push(Bucket { level, cell, count });
        return Slot::Bucket(plan.buckets.len() - 1);
    }
    let me = plan.uppers.len();
    plan.uppers.push(Upper { level, cell, children: [Slot::Empty; 8] });
    for o in 0..8u32 {
        let child = [2 * cell[0] + (o & 1), 2 * cell[1] + (o >> 1 & 1), 2 * cell[2] + (o >> 2 & 1)];
        plan.uppers[me].children[o as usize] = visit(pyramid, level + 1, child, limit, plan);
    }
    Slot::Upper(me)
}

/// A finished out-of-core index. The points of node `id` are in the output
/// store under `node_key(id)`.
#[derive(Debug)]
pub struct OutOfCore {
    pub tree: Octree,
    pub info: SourceInfo,
    pub buckets: usize,
}

/// The cell of the counting grid a position falls in.
fn count_cell(p: [f32; 3], min: [f32; 3], size: f32) -> usize {
    let c = [0, 1, 2].map(|a| (((p[a] - min[a]) / size * SIDE as f32) as usize).min(SIDE - 1));
    c[0] + SIDE * (c[1] + SIDE * c[2])
}

/// Prefix a part with its length, so parts appended one after another can
/// be told apart again.
fn framed(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len() + 4);
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

/// All the points written to a bucket, in the order they were read.
fn read_bucket(store: &dyn ChunkStore, k: usize) -> Result<Points, IoError> {
    let bytes = store.get(&bucket_key(k))?;
    let mut all = Points::default();
    let mut at = 0usize;
    while at < bytes.len() {
        let len = bytes.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes).ok_or_else(|| IoError::Io("A bucket in the working file is cut short.".into()))? as usize;
        let part = bytes.get(at + 4..at + 4 + len).ok_or_else(|| IoError::Io("A bucket in the working file is cut short.".into()))?;
        let points = decode_node(part)?;
        for i in 0..points.len() {
            all.push_from(&points, i);
        }
        at += 4 + len;
    }
    Ok(all)
}

/// Index a source too large for memory. `scratch` holds the buckets while
/// they are sorted and is left empty; `out` receives every node's points.
/// `limit` is the most points a bucket is given (`BUCKET_LIMIT` normally).
pub fn build_out_of_core(src: &mut dyn PointSource, scratch: &mut dyn ChunkStore, out: &mut dyn ChunkStore, opts: &BuildOpts, limit: u64, progress: &mut dyn FnMut(f32)) -> Result<OutOfCore, IoError> {
    let origin = src.info().anchor.map(|v| if v.is_finite() { v.floor() } else { 0.0 });
    let expected = src.info().count.filter(|n| *n > 0);
    progress(0.0);

    // First read: bounds, how many, which attributes, and every intensity.
    let mut batch = Points::default();
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    let mut n = 0u64;
    let mut attrs = Attrs::default();
    let mut intensities = vec![0u32; 1 << 16];
    loop {
        batch.clear();
        if src.read(origin, BATCH, &mut batch)? == 0 {
            break;
        }
        grow(&mut lo, &mut hi, &batch.pos);
        for &v in &batch.intensity {
            intensities[usize::from(v)] += 1;
        }
        attrs.insert(batch.attrs());
        n += batch.len() as u64;
        if let Some(total) = expected {
            progress(0.2 * (n as f32 / total as f32).min(1.0));
        }
    }
    let info = src.info().clone();
    if n == 0 {
        progress(1.0);
        let tree = Octree { nodes: Vec::new(), origin, min: [0.0; 3], max: [0.0; 3], spacing: 0.0, total: 0, attrs, spread: Spread::default() };
        return Ok(OutOfCore { tree, info, buckets: 0 });
    }
    let (root_min, size) = root_cube(lo, hi);
    let cube = |level: u8, cell: [u32; 3]| {
        let side = size / (1u32 << level) as f32;
        ([0, 1, 2].map(|a| root_min[a] + cell[a] as f32 * side), side)
    };

    // Second read: points per grid cell, and heights for the colour spread.
    src.rewind()?;
    let mut counts = vec![0u32; SIDE.pow(3)];
    let mut heights = vec![0u32; HEIGHT_BINS];
    let span = hi[2] - lo[2];
    let mut seen = 0u64;
    loop {
        batch.clear();
        if src.read(origin, BATCH, &mut batch)? == 0 {
            break;
        }
        for p in &batch.pos {
            let cell = count_cell(*p, root_min, size);
            counts[cell] = counts[cell].saturating_add(1);
            let bin = if span > 0.0 { (((p[2] - lo[2]) / span * HEIGHT_BINS as f32) as usize).min(HEIGHT_BINS - 1) } else { 0 };
            heights[bin] += 1;
        }
        seen += batch.len() as u64;
        progress(0.2 + 0.2 * (seen as f32 / n as f32).min(1.0));
    }
    if seen != n {
        return Err(IoError::Format("The file read differently the second time. It may have changed while open.".into()));
    }
    let plan = plan_buckets(&counts, limit);
    if let Some(dense) = plan.buckets.iter().find(|b| b.count > CELL_HARD_LIMIT.max(limit)) {
        return Err(IoError::Unsupported(format!(
            "{} points lie so close together, compared with how far the cloud reaches, that they cannot be split for indexing. A few points far away from the rest can cause this; clip them off in another tool first.",
            dense.count
        )));
    }
    let mut owner = vec![u32::MAX; SIDE.pow(3)];
    for (k, bucket) in plan.buckets.iter().enumerate() {
        let block = SIDE >> bucket.level;
        let base = bucket.cell.map(|c| c as usize * block);
        for z in base[2]..base[2] + block {
            for y in base[1]..base[1] + block {
                for x in base[0]..base[0] + block {
                    owner[x + SIDE * (y + SIDE * z)] = k as u32;
                }
            }
        }
    }

    // Third read: every point into its bucket.
    src.rewind()?;
    let mut pending: Vec<Points> = (0..plan.buckets.len()).map(|_| Points::default()).collect();
    let mut sorted = 0u64;
    loop {
        batch.clear();
        if src.read(origin, BATCH, &mut batch)? == 0 {
            break;
        }
        for i in 0..batch.len() {
            let k = owner[count_cell(batch.pos[i], root_min, size)] as usize;
            let Some(bucket) = pending.get_mut(k) else {
                return Err(IoError::Format("The file read differently the third time. It may have changed while open.".into()));
            };
            bucket.push_from(&batch, i);
            if bucket.len() >= FLUSH {
                scratch.append(&bucket_key(k), &framed(&encode_node(bucket)))?;
                bucket.clear();
            }
        }
        sorted += batch.len() as u64;
        progress(0.4 + 0.2 * (sorted as f32 / n as f32).min(1.0));
    }
    for (k, bucket) in pending.iter().enumerate() {
        if !bucket.is_empty() {
            scratch.append(&bucket_key(k), &framed(&encode_node(bucket)))?;
        }
    }
    drop(pending);

    // Each bucket indexed in memory; its root is kept apart for the levels above.
    let mut nodes: Vec<Node> = plan
        .uppers
        .iter()
        .map(|u| {
            let (min, size) = cube(u.level, u.cell);
            Node { level: u.level, min, size, count: 0, children: [NONE; 8] }
        })
        .collect();
    let mut roots = vec![0u32; plan.buckets.len()];
    for (k, bucket) in plan.buckets.iter().enumerate() {
        let points = read_bucket(scratch, k)?;
        scratch.remove(&bucket_key(k))?;
        let (min, side) = cube(bucket.level, bucket.cell);
        let (mut sub, chunks) = index(&points, min, side, bucket.level, opts, &mut |_| {});
        drop(points);
        let offset = u32::try_from(nodes.len()).map_err(|_| IoError::Unsupported("This cloud makes too many nodes.".into()))?;
        for node in &mut sub {
            for child in &mut node.children {
                if *child != NONE {
                    *child += offset;
                }
            }
        }
        nodes.extend(sub);
        for (i, chunk) in chunks.iter().enumerate().skip(1) {
            out.put(&node_key(offset + i as u32), &encode_node(chunk))?;
        }
        scratch.put(&root_key(k), &encode_node(&chunks[0]))?;
        roots[k] = offset;
        progress(0.6 + 0.35 * (k + 1) as f32 / plan.buckets.len() as f32);
    }
    for (u, upper) in plan.uppers.iter().enumerate() {
        for (o, slot) in upper.children.iter().enumerate() {
            nodes[u].children[o] = match slot {
                Slot::Empty => NONE,
                Slot::Upper(v) => *v as u32,
                Slot::Bucket(k) => roots[*k],
            };
        }
    }

    // The levels above the buckets, deepest first: each keeps the first point
    // in every cell of its lattice from the samples of its halves, and the
    // rest stay where they were.
    let grid = grid_of(opts);
    let cells = (grid as usize).pow(3);
    let mut samples: Vec<Points> = (0..plan.uppers.len()).map(|_| Points::default()).collect();
    for u in (0..plan.uppers.len()).rev() {
        let (min, side) = cube(plan.uppers[u].level, plan.uppers[u].cell);
        let mut occupied = vec![0u64; cells.div_ceil(64)];
        let mut taken = Points::default();
        for slot in plan.uppers[u].children {
            let from = match slot {
                Slot::Empty => continue,
                Slot::Upper(v) => std::mem::take(&mut samples[v]),
                Slot::Bucket(k) => decode_node(&scratch.get(&root_key(k))?)?,
            };
            let mut rest = Points::default();
            for i in 0..from.len() {
                let p = from.pos[i];
                let c = [0, 1, 2].map(|a| (((p[a] - min[a]) / side * grid as f32) as u32).min(grid - 1) as usize);
                let bit = c[0] + grid as usize * (c[1] + grid as usize * c[2]);
                let (word, mask) = (bit >> 6, 1u64 << (bit & 63));
                if occupied[word] & mask == 0 {
                    occupied[word] |= mask;
                    taken.push_from(&from, i);
                } else {
                    rest.push_from(&from, i);
                }
            }
            match slot {
                Slot::Upper(v) => samples[v] = rest,
                Slot::Bucket(k) => scratch.put(&root_key(k), &encode_node(&rest))?,
                Slot::Empty => {}
            }
        }
        samples[u] = taken;
    }
    for (u, sample) in samples.iter().enumerate() {
        nodes[u].count = sample.len() as u32;
        out.put(&node_key(u as u32), &encode_node(sample))?;
    }
    for (k, &root) in roots.iter().enumerate() {
        let bytes = scratch.get(&root_key(k))?;
        nodes[root as usize].count = decode_node(&bytes)?.len() as u32;
        out.put(&node_key(root), &bytes)?;
        scratch.remove(&root_key(k))?;
    }
    let stored: u64 = nodes.iter().map(|node| u64::from(node.count)).sum();
    if stored != n {
        return Err(IoError::Format(format!("Indexing placed {stored} of {n} points. The file may have changed while open.")));
    }
    progress(1.0);

    // Colours are spread over the middle 96% of heights and intensities.
    let mut spread = Spread::default();
    if let Some([a, b]) = middle_of(&heights) {
        spread.z = if span > 0.0 {
            let bin = span / HEIGHT_BINS as f32;
            [lo[2] + (a + 0.5) * bin, lo[2] + (b + 0.5) * bin]
        } else {
            [lo[2] - 0.5, lo[2] + 0.5]
        };
    }
    if attrs.contains(Attrs::INTENSITY) {
        if let Some(range) = middle_of(&intensities) {
            spread.intensity = range;
        }
    }
    let tree = Octree { nodes, origin, min: lo, max: hi, spacing: size / grid as f32, total: n, attrs, spread };
    Ok(OutOfCore { tree, info, buckets: plan.buckets.len() })
}
