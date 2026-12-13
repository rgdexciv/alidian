//! A raster over the plan: one value a cell, NaN where nothing is known.
//! Terrain, slope, cut and fill, deviation and change are grids.

use serde::{Deserialize, Serialize};

/// The most cells a grid may have.
pub const MOST_CELLS: usize = 16_000_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
