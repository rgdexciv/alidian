//! How a tree and its nodes travel as bytes: between the import worker and
//! the view today, and to and from browser storage later. Everything is
//! little-endian. Bytes are checked on the way in, because drawing and
//! picking walk these structures without looking back.

use crate::cloud::{Attrs, Points};
use crate::io::{take, IoError};
use crate::octree::{Node, Octree, Spread, NONE};

const TREE_MAGIC: &[u8; 4] = b"DTR2";
const TREE_HEADER: usize = 85;
const NODE_BYTES: usize = 53;

fn damaged(what: &str) -> IoError {
    IoError::Format(format!("The stored {what} is damaged."))
}

// --- nodes -----------------------------------------------------------------

/// A node's points as bytes: six sections in the order of `Points`' fields,
/// each a `u32` element count followed by the elements.
pub fn encode_node(p: &Points) -> Vec<u8> {
    let n = p.len();
    let mut out = Vec::with_capacity(24 + n * 23);
    let count = |out: &mut Vec<u8>, len: usize| out.extend_from_slice(&(len as u32).to_le_bytes());
    count(&mut out, p.pos.len());
    for v in p.pos.iter().flatten() {
        out.extend_from_slice(&v.to_le_bytes());
    }
    count(&mut out, p.rgb.len());
    for v in &p.rgb {
        out.extend_from_slice(v);
    }
    count(&mut out, p.intensity.len());
    for v in &p.intensity {
        out.extend_from_slice(&v.to_le_bytes());
    }
    count(&mut out, p.class.len());
    out.extend_from_slice(&p.class);
    count(&mut out, p.ret.len());
    out.extend_from_slice(&p.ret);
    count(&mut out, p.index.len());
    for v in &p.index {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Takes sections off the front of a byte slice.
struct Sections<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Sections<'a> {
    /// The next section's elements, each `width` bytes wide.
    fn next(&mut self, width: usize) -> Result<&'a [u8], IoError> {
        let header = self.bytes.get(self.at..self.at + 4).ok_or_else(|| damaged("node"))?;
        let count = u32::from_le_bytes(take(header, 0)) as usize;
        let start = self.at + 4;
        let end = count.checked_mul(width).and_then(|len| start.checked_add(len)).ok_or_else(|| damaged("node"))?;
        let body = self.bytes.get(start..end).ok_or_else(|| damaged("node"))?;
        self.at = end;
        Ok(body)
    }
}

pub fn decode_node(bytes: &[u8]) -> Result<Points, IoError> {
    let mut sections = Sections { bytes, at: 0 };
    let pos: Vec<[f32; 3]> = sections.next(12)?.chunks_exact(12).map(|c| [0, 4, 8].map(|at| f32::from_le_bytes(take(c, at)))).collect();
    let rgb: Vec<[u8; 3]> = sections.next(3)?.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let intensity: Vec<u16> = sections.next(2)?.chunks_exact(2).map(|c| u16::from_le_bytes(take(c, 0))).collect();
    let class = sections.next(1)?.to_vec();
    let ret = sections.next(1)?.to_vec();
    let index: Vec<u32> = sections.next(4)?.chunks_exact(4).map(|c| u32::from_le_bytes(take(c, 0))).collect();
    if sections.at != bytes.len() {
        return Err(damaged("node"));
    }
    let n = pos.len();
    let optional_ok = |len: usize| len == 0 || len == n;
    if index.len() != n || !optional_ok(rgb.len()) || !optional_ok(intensity.len()) || !optional_ok(class.len()) || !optional_ok(ret.len()) {
        return Err(damaged("node"));
    }
    if !pos.iter().flatten().all(|v| v.is_finite()) {
        return Err(damaged("node"));
    }
    Ok(Points { pos, rgb, intensity, class, ret, index })
}

// --- trees -----------------------------------------------------------------

pub fn tree_to_bytes(tree: &Octree) -> Vec<u8> {
    let mut out = Vec::with_capacity(TREE_HEADER + tree.nodes.len() * NODE_BYTES);
    out.extend_from_slice(TREE_MAGIC);
    for v in tree.origin {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in tree.min.iter().chain(&tree.max) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&tree.spacing.to_le_bytes());
    out.extend_from_slice(&tree.total.to_le_bytes());
    out.push(tree.attrs.bits());
    out.extend_from_slice(&(tree.nodes.len() as u32).to_le_bytes());
    for v in tree.spread.z.iter().chain(&tree.spread.intensity) {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for node in &tree.nodes {
        out.push(node.level);
        for v in node.min {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&node.size.to_le_bytes());
        out.extend_from_slice(&node.count.to_le_bytes());
        for child in node.children {
            out.extend_from_slice(&child.to_le_bytes());
        }
    }
    out
}

pub fn tree_from_bytes(b: &[u8]) -> Result<Octree, IoError> {
    if b.len() < TREE_HEADER || !b.starts_with(TREE_MAGIC) {
        return Err(damaged("index"));
    }
    let f32_at = |at: usize| f32::from_le_bytes(take(b, at));
    let origin = [4, 12, 20].map(|at| f64::from_le_bytes(take(b, at)));
    let min = [28, 32, 36].map(f32_at);
    let max = [40, 44, 48].map(f32_at);
    let spacing = f32_at(52);
    let total = u64::from_le_bytes(take(b, 56));
    let attrs = Attrs::from_bits(b[64]);
    let count = u32::from_le_bytes(take(b, 65)) as usize;
    if count.checked_mul(NODE_BYTES).and_then(|len| len.checked_add(TREE_HEADER)) != Some(b.len()) {
        return Err(damaged("index"));
    }
    let spread = Spread { z: [69, 73].map(f32_at), intensity: [77, 81].map(f32_at) };
    let finite = origin.iter().all(|v| v.is_finite()) && min.iter().chain(&max).all(|v| v.is_finite()) && spacing.is_finite() && spread.z.iter().chain(&spread.intensity).all(|v| v.is_finite());
    if !finite {
        return Err(damaged("index"));
    }

    let mut nodes = Vec::with_capacity(count);
    let mut has_parent = vec![false; count];
    let mut sum = 0u64;
    for (i, raw) in b[TREE_HEADER..].chunks_exact(NODE_BYTES).enumerate() {
        let node = Node {
            level: raw[0],
            min: [1, 5, 9].map(|at| f32::from_le_bytes(take(raw, at))),
            size: f32::from_le_bytes(take(raw, 13)),
            count: u32::from_le_bytes(take(raw, 17)),
            children: [0, 1, 2, 3, 4, 5, 6, 7].map(|k| u32::from_le_bytes(take(raw, 21 + k * 4))),
        };
        if !(node.min.iter().all(|v| v.is_finite()) && node.size.is_finite() && node.size > 0.0) {
            return Err(damaged("index"));
        }
        for &child in &node.children {
            if child == NONE {
                continue;
            }
            // A child always comes after its parent and has one parent, so
            // the links can never loop.
            let c = child as usize;
            if c <= i || c >= count || std::mem::replace(&mut has_parent[c], true) {
                return Err(damaged("index"));
            }
        }
        sum += u64::from(node.count);
        nodes.push(node);
    }
    if sum != total {
        return Err(damaged("index"));
    }
    Ok(Octree { nodes, origin, min, max, spacing, total, attrs, spread })
}

// --- what the renderer wants ------------------------------------------------

impl Points {
    /// Colour with full alpha; white where the cloud has no colour.
    pub fn gpu_rgba(&self) -> Vec<[u8; 4]> {
        if self.rgb.len() == self.pos.len() {
            self.rgb.iter().map(|c| [c[0], c[1], c[2], 255]).collect()
        } else {
            vec![[255; 4]; self.pos.len()]
        }
    }

    /// `intensity | class << 16 | return << 24` per point. Bit 31 is left
    /// for the show to mark points an agent just painted.
    pub fn gpu_aux(&self) -> Vec<u32> {
        (0..self.pos.len())
            .map(|i| {
                let intensity = u32::from(self.intensity.get(i).copied().unwrap_or(0));
                let class = u32::from(self.class.get(i).copied().unwrap_or(0));
                let ret = u32::from(self.ret.get(i).copied().unwrap_or(0) & 0x7F);
                intensity | class << 16 | ret << 24
            })
            .collect()
    }

    /// Bytes this node holds in memory.
    pub fn bytes(&self) -> usize {
        self.pos.len() * 12 + self.rgb.len() * 3 + self.intensity.len() * 2 + self.class.len() + self.ret.len() + self.index.len() * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_columns_pack_as_the_shader_expects() {
        let p = Points { pos: vec![[0.0; 3]; 2], rgb: vec![[1, 2, 3], [4, 5, 6]], intensity: vec![0x1234, 1], class: vec![5, 6], ret: vec![0x21, 0], index: vec![0, 1] };
        assert_eq!(p.gpu_rgba(), vec![[1, 2, 3, 255], [4, 5, 6, 255]]);
        assert_eq!(p.gpu_aux(), vec![0x2105_1234, 0x0006_0001]);
        let bare = Points { pos: vec![[0.0; 3]], index: vec![0], ..Points::default() };
        assert_eq!(bare.gpu_rgba(), vec![[255; 4]]);
        assert_eq!(bare.gpu_aux(), vec![0]);
        assert_eq!(bare.bytes(), 16);
    }
}
