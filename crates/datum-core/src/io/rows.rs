//! Shared reading loop for formats that are a table of rows (PLY, PCD, text).
//! A format only has to hand over one row at a time as eight numbers; unit
//! guessing, bad-row counting, warnings and indexing live here.

use super::{plural, IoError, PointSource, SourceInfo};
use crate::cloud::{Attrs, Points};

/// Slots of a row: x y z, red green blue, intensity, class.
pub(crate) const X: usize = 0;
pub(crate) const R: usize = 3;
pub(crate) const INTENSITY: usize = 6;
pub(crate) const CLASS: usize = 7;
pub(crate) type RowVals = [f64; 8];

pub(crate) enum Row {
    /// `vals` holds a row.
    Point,
    /// A row was there but could not be understood.
    Skip,
    End,
}

/// What a format's rows carry.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Shape {
    pub rgb: bool,
    pub intensity: bool,
    pub class: bool,
    /// Colour is stored as floating point.
    pub rgb_float: bool,
    /// Intensity is stored as floating point.
    pub intensity_float: bool,
    pub count: Option<u64>,
}

pub(crate) trait RowReader {
    fn shape(&self) -> Shape;
    fn next_row(&mut self, vals: &mut RowVals) -> Result<Row, IoError>;
    fn rewind(&mut self) -> Result<(), IoError>;
    /// After `End`: `(promised, held)` when the file stopped before the count
    /// in its header.
    fn shortfall(&self) -> Option<(u64, u64)> {
        None
    }
    /// How the columns were read, for files whose columns can be chosen.
    fn layout(&self) -> Option<super::TextLayout> {
        None
    }
}

/// How stored values map onto bytes and 16-bit intensity.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scale {
    AsIs,
    /// 0 to 1.
    Unit,
    /// 16-bit colour.
    Wide,
    /// Leica PTS intensity, -2048 to 2047.
    Pts,
}

const SAMPLE_ROWS: usize = 4096;

pub(crate) struct Rows<R: RowReader> {
    inner: R,
    shape: Shape,
    rgb: Scale,
    intensity: Scale,
    info: SourceInfo,
    /// Rows seen so far, good or bad: the next point's index.
    row: u64,
    bad: u64,
    done: bool,
    /// Warnings that came from opening the file; reading adds after these.
    kept_warnings: usize,
}

fn fractional(v: f64) -> bool {
    v.is_finite() && v.fract() != 0.0
}

impl<R: RowReader> Rows<R> {
    /// Look at the first rows to settle units and an anchor, then start over.
    pub fn open(mut inner: R, warnings: Vec<String>) -> Result<Rows<R>, IoError> {
        let shape = inner.shape();
        let mut vals = [0.0; 8];
        let mut anchor = None;
        let (mut rgb_max, mut rgb_frac) = (0.0_f64, false);
        let (mut i_min, mut i_max, mut i_frac) = (f64::INFINITY, f64::NEG_INFINITY, false);
        for _ in 0..SAMPLE_ROWS {
            match inner.next_row(&mut vals)? {
                Row::End => break,
                Row::Skip => continue,
                Row::Point => {}
            }
            if !vals[X..X + 3].iter().all(|v| v.is_finite()) {
                continue;
            }
            anchor.get_or_insert([vals[0], vals[1], vals[2]]);
            for &c in &vals[R..R + 3] {
                if c.is_finite() {
                    rgb_max = rgb_max.max(c);
                    rgb_frac |= fractional(c);
                }
            }
            let i = vals[INTENSITY];
            if i.is_finite() {
                i_min = i_min.min(i);
                i_max = i_max.max(i);
                i_frac |= fractional(i);
            }
        }
        inner.rewind()?;

        let rgb = if rgb_max > 255.0 {
            Scale::Wide
        } else if rgb_max <= 1.0 && rgb_max > 0.0 && (rgb_frac || shape.rgb_float) {
            Scale::Unit
        } else {
            Scale::AsIs
        };
        let intensity = if i_min < 0.0 {
            Scale::Pts
        } else if i_max <= 1.0 && i_max > 0.0 && (i_frac || shape.intensity_float) {
            Scale::Unit
        } else {
            Scale::AsIs
        };

        let mut attrs = Attrs::default();
        if shape.rgb {
            attrs.insert(Attrs::RGB);
        }
        if shape.intensity {
            attrs.insert(Attrs::INTENSITY);
        }
        if shape.class {
            attrs.insert(Attrs::CLASS);
        }
        let kept_warnings = warnings.len();
        let info = SourceInfo { count: shape.count, bounds: None, attrs, anchor: anchor.unwrap_or([0.0; 3]), warnings, crs: Vec::new(), layout: inner.layout() };
        Ok(Rows { inner, shape, rgb, intensity, info, row: 0, bad: 0, done: false, kept_warnings })
    }

    fn push(&self, vals: &RowVals, origin: [f64; 3], out: &mut Points) -> bool {
        let mut pos = [0f32; 3];
        for a in 0..3 {
            let v = (vals[a] - origin[a]) as f32;
            if !v.is_finite() {
                return false;
            }
            pos[a] = v;
        }
        out.pos.push(pos);
        out.index.push(self.row.min(u64::from(u32::MAX)) as u32);
        if self.shape.rgb {
            let byte = |v: f64| {
                let scaled = match self.rgb {
                    Scale::Unit => v * 255.0,
                    Scale::Wide => (v / 256.0).floor(),
                    Scale::AsIs | Scale::Pts => v,
                };
                // `as` saturates and sends NaN to zero.
                scaled.round() as u8
            };
            out.rgb.push([byte(vals[R]), byte(vals[R + 1]), byte(vals[R + 2])]);
        }
        if self.shape.intensity {
            let v = vals[INTENSITY];
            let scaled = match self.intensity {
                Scale::Unit => v * 65535.0,
                Scale::Pts => (v + 2048.0) * 16.0,
                Scale::AsIs | Scale::Wide => v,
            };
            out.intensity.push(scaled.round() as u16);
        }
        if self.shape.class {
            out.class.push(vals[CLASS].round() as u8);
        }
        true
    }

    fn finish(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        if let Some((promised, held)) = self.inner.shortfall() {
            self.info.count = Some(held);
            self.info.warnings.push(format!("The header promises {promised} points but the file holds {held}."));
        }
        if self.bad > 0 {
            let what = plural(self.bad, "row was skipped: it does", "rows were skipped: they do");
            self.info.warnings.push(format!("{what} not hold a valid point."));
        }
    }
}

impl<R: RowReader> PointSource for Rows<R> {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError> {
        if self.done {
            return Ok(0);
        }
        let mut vals = [0.0; 8];
        let mut appended = 0;
        while appended < max {
            match self.inner.next_row(&mut vals)? {
                Row::End => {
                    self.finish();
                    break;
                }
                Row::Skip => self.bad += 1,
                Row::Point => {
                    if self.push(&vals, origin, out) {
                        appended += 1;
                    } else {
                        self.bad += 1;
                    }
                }
            }
            self.row += 1;
        }
        Ok(appended)
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.inner.rewind()?;
        self.row = 0;
        self.bad = 0;
        self.done = false;
        self.info.warnings.truncate(self.kept_warnings);
        self.info.count = self.shape.count;
        Ok(())
    }
}
