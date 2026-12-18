//! A raster over the plan: one value a cell, NaN where nothing is known.
//! Terrain, slope, cut and fill, deviation and change are grids.

use serde::{Deserialize, Serialize};

/// The most cells a grid may have.
pub const MOST_CELLS: usize = 16_000_000;

/// Cells travel as base64 of little-endian f32 (NaN where nothing is
/// known), and a grid read from a file or a worker is checked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "GridFile", into = "GridFile")]
pub struct Grid {
    /// The lower-left corner of the lower-left cell, in world x and y.
    pub origin: [f64; 2],
    /// The side of a cell, in metres.
    pub cell: f64,
    pub cols: usize,
    pub rows: usize,
    /// Row by row from the south, each row from the west.
    pub values: Vec<f32>,
}

#[derive(Serialize, Deserialize)]
struct Packed {
    f32: String,
}

#[derive(Serialize, Deserialize)]
struct GridFile {
    origin: [f64; 2],
    cell: f64,
    cols: usize,
    rows: usize,
    values: Packed,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk.first().copied().unwrap_or(0), chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (k, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            if k <= chunk.len() {
                out.push(char::from(B64[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn decode(text: &str, want: usize) -> Result<Vec<u8>, String> {
    let bad = || "The grid's cells could not be read.".to_string();
    let t = text.as_bytes();
    if t.len() != want.div_ceil(3) * 4 {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(want);
    for quad in t.chunks(4) {
        let mut n = 0u32;
        let mut pad = 0;
        for &c in quad {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => {
                    pad += 1;
                    0
                }
                _ => return Err(bad()),
            };
            n = (n << 6) | u32::from(v);
        }
        let got = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(got.get(..3 - pad.min(2)).unwrap_or(&[]));
    }
    out.truncate(want);
    if out.len() != want {
        return Err(bad());
    }
    Ok(out)
}

impl TryFrom<GridFile> for Grid {
    type Error = String;

    fn try_from(f: GridFile) -> Result<Grid, String> {
        let cells = f.cols.checked_mul(f.rows).filter(|n| *n <= MOST_CELLS).ok_or_else(|| format!("A grid holds at most {MOST_CELLS} cells."))?;
        let bytes = decode(&f.values.f32, cells * 4)?;
        let values = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let g = Grid { origin: f.origin, cell: f.cell, cols: f.cols, rows: f.rows, values };
        g.check()?;
        Ok(g)
    }
}

impl From<Grid> for GridFile {
    fn from(g: Grid) -> GridFile {
        let bytes: Vec<u8> = g.values.iter().flat_map(|v| v.to_le_bytes()).collect();
        GridFile { origin: g.origin, cell: g.cell, cols: g.cols, rows: g.rows, values: Packed { f32: encode(&bytes) } }
    }
}

/// What a grid holds, over the cells that hold anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct GridStats {
    pub cells: usize,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
}

impl Grid {
    /// An empty grid over the plan from `lo` to `hi`, refused when the cell is
    /// not a size or the grid would be too big.
    pub fn new(lo: [f64; 2], hi: [f64; 2], cell: f64) -> Result<Grid, String> {
        if !(cell.is_finite() && cell > 0.0) {
            return Err("A grid needs a cell size above zero.".into());
        }
        if !lo.iter().chain(&hi).all(|v| v.is_finite()) || hi[0] < lo[0] || hi[1] < lo[1] {
            return Err("A grid needs an area to cover.".into());
        }
        let cols = ((hi[0] - lo[0]) / cell).ceil().max(1.0);
        let rows = ((hi[1] - lo[1]) / cell).ceil().max(1.0);
        if cols * rows > MOST_CELLS as f64 {
            return Err(format!("A {cell} m grid over this area needs {:.0} cells, more than the {MOST_CELLS} a grid may have: choose a larger cell.", cols * rows));
        }
        let (cols, rows) = (cols as usize, rows as usize);
        Ok(Grid { origin: lo, cell, cols, rows, values: vec![f32::NAN; cols * rows] })
    }

    /// The cell holding a place in plan.
    /// Whether the grid is whole: a cell size, a place, and one value a cell
    /// within the cap.
    pub fn check(&self) -> Result<(), String> {
        if !(self.cell.is_finite() && self.cell > 0.0) || !self.origin.iter().all(|v| v.is_finite()) {
            return Err("The grid has no cell size or no place.".into());
        }
        let cells = self.cols.checked_mul(self.rows).filter(|n| *n > 0 && *n <= MOST_CELLS).ok_or("The grid has no cells, or too many.")?;
        if self.values.len() != cells {
            return Err("The grid's cells do not match its size.".into());
        }
        Ok(())
    }

    pub fn cell_of(&self, x: f64, y: f64) -> Option<(usize, usize)> {
        let c = ((x - self.origin[0]) / self.cell).floor();
        let r = ((y - self.origin[1]) / self.cell).floor();
        (c >= 0.0 && r >= 0.0 && (c as usize) < self.cols && (r as usize) < self.rows).then(|| (c as usize, r as usize))
    }

    pub fn get(&self, col: usize, row: usize) -> Option<f32> {
        if col >= self.cols || row >= self.rows {
            return None;
        }
        self.values.get(row * self.cols + col).copied().filter(|v| !v.is_nan())
    }

    pub fn set(&mut self, col: usize, row: usize, value: f32) {
        if col < self.cols && row < self.rows {
            if let Some(slot) = self.values.get_mut(row * self.cols + col) {
                *slot = value;
            }
        }
    }

    /// The value at a place in plan; `None` off the grid or where nothing is known.
    pub fn at(&self, x: f64, y: f64) -> Option<f32> {
        let (c, r) = self.cell_of(x, y)?;
        self.get(c, r)
    }

    /// The height at a place, between the four nearest cell middles (exact
    /// for a plane); the nearest cell's where one of them is unknown; none
    /// off the grid or in a hole.
    pub fn sample(&self, x: f64, y: f64) -> Option<f32> {
        let fx = (x - self.origin[0]) / self.cell - 0.5;
        let fy = (y - self.origin[1]) / self.cell - 0.5;
        let (c0, r0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - c0, fy - r0);
        let get = |c: f64, r: f64| if c >= 0.0 && r >= 0.0 && c.is_finite() && r.is_finite() { self.get(c as usize, r as usize) } else { None };
        match (get(c0, r0), get(c0 + 1.0, r0), get(c0, r0 + 1.0), get(c0 + 1.0, r0 + 1.0)) {
            (Some(a), Some(b), Some(c), Some(d)) => {
                let (a, b, c, d) = (f64::from(a), f64::from(b), f64::from(c), f64::from(d));
                let low = a + (b - a) * tx;
                let high = c + (d - c) * tx;
                Some((low + (high - low) * ty) as f32)
            }
            _ => self.at(x, y),
        }
    }

    /// The middle of a cell, in plan.
    pub fn centre(&self, col: usize, row: usize) -> [f64; 2] {
        [self.origin[0] + (col as f64 + 0.5) * self.cell, self.origin[1] + (row as f64 + 0.5) * self.cell]
    }

    pub fn stats(&self) -> GridStats {
        let mut s = GridStats { cells: 0, min: f64::INFINITY, max: f64::NEG_INFINITY, mean: 0.0 };
        let mut sum = 0.0;
        for v in self.values.iter().filter(|v| !v.is_nan()) {
            let v = f64::from(*v);
            s.cells += 1;
            s.min = s.min.min(v);
            s.max = s.max.max(v);
            sum += v;
        }
        if s.cells == 0 {
            return GridStats::default();
        }
        s.mean = sum / s.cells as f64;
        s
    }

    /// The grid as an ESRI ASCII grid: a header, then rows from the north.
    pub fn to_ascii(&self) -> String {
        let mut out = format!("ncols {}\nnrows {}\nxllcorner {}\nyllcorner {}\ncellsize {}\nNODATA_value -9999\n", self.cols, self.rows, self.origin[0], self.origin[1], self.cell);
        for row in (0..self.rows).rev() {
            let line: Vec<String> = (0..self.cols).map(|col| self.get(col, row).map_or_else(|| "-9999".to_string(), |v| format!("{:.3}", v))).collect();
            out.push_str(&line.join(" "));
            out.push('\n');
        }
        out
    }
}
