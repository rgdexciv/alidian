//! The point model: columns of points, which columns exist, and bounds.

use std::ops::BitOr;

/// Columns of points. `pos` and `index` always have one entry per point.
/// Every other column is either empty (the source has no such attribute) or
/// has one entry per point.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Points {
    /// Position relative to the scene origin.
    pub pos: Vec<[f32; 3]>,
    pub rgb: Vec<[u8; 3]>,
    pub intensity: Vec<u16>,
    pub class: Vec<u8>,
    /// Return number in the low four bits, number of returns in the high four.
    pub ret: Vec<u8>,
    /// Place of the point in its source file, counting from zero.
    pub index: Vec<u32>,
}

impl Points {
    pub fn len(&self) -> usize {
        self.pos.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pos.is_empty()
    }

    pub fn clear(&mut self) {
        self.pos.clear();
        self.rgb.clear();
        self.intensity.clear();
        self.class.clear();
        self.ret.clear();
        self.index.clear();
    }

    pub fn attrs(&self) -> Attrs {
        let mut attrs = Attrs::default();
        if !self.rgb.is_empty() {
            attrs.insert(Attrs::RGB);
        }
        if !self.intensity.is_empty() {
            attrs.insert(Attrs::INTENSITY);
        }
        if !self.class.is_empty() {
            attrs.insert(Attrs::CLASS);
        }
        if !self.ret.is_empty() {
            attrs.insert(Attrs::RETURNS);
        }
        attrs
    }

    /// Copy point `i` of `from` onto the end. Columns `from` lacks stay empty.
    pub fn push_from(&mut self, from: &Points, i: usize) {
        let Some(&pos) = from.pos.get(i) else {
            return;
        };
        self.pos.push(pos);
        self.index.push(from.index.get(i).copied().unwrap_or(0));
        if let Some(&v) = from.rgb.get(i) {
            self.rgb.push(v);
        }
        if let Some(&v) = from.intensity.get(i) {
            self.intensity.push(v);
        }
        if let Some(&v) = from.class.get(i) {
            self.class.push(v);
        }
        if let Some(&v) = from.ret.get(i) {
            self.ret.push(v);
        }
    }
}

/// Which optional columns a cloud has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs(u8);

impl Attrs {
    pub const RGB: Attrs = Attrs(1);
    pub const INTENSITY: Attrs = Attrs(2);
    pub const CLASS: Attrs = Attrs(4);
    pub const RETURNS: Attrs = Attrs(8);

    pub fn contains(self, other: Attrs) -> bool {
        self.0 & other.0 == other.0
    }

    pub fn insert(&mut self, other: Attrs) {
        self.0 |= other.0;
    }

    pub fn bits(self) -> u8 {
        self.0
    }

    pub fn from_bits(bits: u8) -> Attrs {
        Attrs(bits & 15)
    }
}

impl BitOr for Attrs {
    type Output = Attrs;

    fn bitor(self, rhs: Attrs) -> Attrs {
        Attrs(self.0 | rhs.0)
    }
}

/// A box in world coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    /// The box that holds nothing; adding a point makes it that point.
    pub const EMPTY: Aabb = Aabb { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] };

    pub fn is_empty(&self) -> bool {
        (0..3).any(|a| !(self.min[a] <= self.max[a]))
    }

    pub fn is_finite(&self) -> bool {
        self.min.iter().chain(&self.max).all(|v| v.is_finite())
    }

    pub fn add(&mut self, p: [f64; 3]) {
        for a in 0..3 {
            self.min[a] = self.min[a].min(p[a]);
            self.max[a] = self.max[a].max(p[a]);
        }
    }

    pub fn center(&self) -> [f64; 3] {
        [0, 1, 2].map(|a| (self.min[a] + self.max[a]) * 0.5)
    }

    pub fn size(&self) -> [f64; 3] {
        [0, 1, 2].map(|a| (self.max[a] - self.min[a]).max(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_box_becomes_the_first_point() {
        let mut b = Aabb::EMPTY;
        assert!(b.is_empty());
        b.add([1.0, 2.0, 3.0]);
        assert!(!b.is_empty());
        assert_eq!(b.min, [1.0, 2.0, 3.0]);
        assert_eq!(b.size(), [0.0; 3]);
        b.add([-1.0, 5.0, 3.0]);
        assert_eq!(b.center(), [0.0, 3.5, 3.0]);
    }

    #[test]
    fn push_from_keeps_columns_in_step() {
        let from = Points { pos: vec![[1.0; 3], [2.0; 3]], rgb: vec![[1, 2, 3], [4, 5, 6]], index: vec![7, 8], ..Points::default() };
        let mut to = Points::default();
        to.push_from(&from, 1);
        to.push_from(&from, 9);
        assert_eq!(to.pos, vec![[2.0; 3]]);
        assert_eq!(to.rgb, vec![[4, 5, 6]]);
        assert_eq!(to.index, vec![8]);
        assert!(to.intensity.is_empty());
        assert_eq!(to.attrs(), Attrs::RGB);
    }
}
