//! A point source that is already in memory: generated scenes and tests.

use super::{IoError, PointSource, SourceInfo};
use crate::cloud::{Attrs, Points};

pub struct MemSource {
    pos: Vec<[f64; 3]>,
    rgb: Vec<[u8; 3]>,
    intensity: Vec<u16>,
    class: Vec<u8>,
    next: usize,
    info: SourceInfo,
}

impl MemSource {
    /// Points in world coordinates.
    pub fn new(pos: Vec<[f64; 3]>) -> MemSource {
        let anchor = pos.iter().copied().find(|p| p.iter().all(|v| v.is_finite())).unwrap_or([0.0; 3]);
        let info = SourceInfo { count: Some(pos.len() as u64), bounds: None, attrs: Attrs::default(), anchor, warnings: Vec::new(), crs: Vec::new(), layout: None };
        MemSource { pos, rgb: Vec::new(), intensity: Vec::new(), class: Vec::new(), next: 0, info }
    }

    /// One colour per point; ignored when the lengths differ.
    pub fn with_rgb(mut self, rgb: Vec<[u8; 3]>) -> MemSource {
        if rgb.len() == self.pos.len() {
            self.rgb = rgb;
            self.info.attrs.insert(Attrs::RGB);
        }
        self
    }

    pub fn with_intensity(mut self, intensity: Vec<u16>) -> MemSource {
        if intensity.len() == self.pos.len() {
            self.intensity = intensity;
            self.info.attrs.insert(Attrs::INTENSITY);
        }
        self
    }

    pub fn with_class(mut self, class: Vec<u8>) -> MemSource {
        if class.len() == self.pos.len() {
            self.class = class;
            self.info.attrs.insert(Attrs::CLASS);
        }
        self
    }
}

impl PointSource for MemSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError> {
        let mut appended = 0;
        while appended < max && self.next < self.pos.len() {
            let i = self.next;
            self.next += 1;
            let p = self.pos[i];
            let pos = [(p[0] - origin[0]) as f32, (p[1] - origin[1]) as f32, (p[2] - origin[2]) as f32];
            if !pos.iter().all(|v| v.is_finite()) {
                continue;
            }
            out.pos.push(pos);
            out.index.push(i.min(u32::MAX as usize) as u32);
            if let Some(&v) = self.rgb.get(i) {
                out.rgb.push(v);
            }
            if let Some(&v) = self.intensity.get(i) {
                out.intensity.push(v);
            }
            if let Some(&v) = self.class.get(i) {
                out.class.push(v);
            }
            appended += 1;
        }
        Ok(appended)
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.next = 0;
        Ok(())
    }
}
