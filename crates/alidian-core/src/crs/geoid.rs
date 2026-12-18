//! EGM2008 geoid undulations over the Philippines, from an embedded grid
//! made by scripts/geoid-grid.sh out of NGA's 2.5′ EGM2008 grid: 4° to 21° N,
//! 116° to 127° E every 2.5′, rows from the south, each from the west, every
//! value a little-endian u16 counting 2 mm steps above 8 m.

const GRID: &[u8] = include_bytes!("egm2008_ph.bin");
pub const ROWS: usize = 409;
pub const COLS: usize = 265;
pub const SOUTH: f64 = 4.0;
pub const NORTH: f64 = 21.0;
pub const WEST: f64 = 116.0;
pub const EAST: f64 = 127.0;
/// Nodes per degree.
const PER_DEGREE: f64 = 24.0;
const BASE_M: f64 = 8.0;
const STEP_M: f64 = 0.002;

const _: () = assert!(GRID.len() == ROWS * COLS * 2);

/// The undulation at a grid node, in metres.
pub fn node(row: usize, col: usize) -> f64 {
    let at = (row * COLS + col) * 2;
    BASE_M + STEP_M * f64::from(u16::from_le_bytes([GRID[at], GRID[at + 1]]))
}

/// The geoid's height above the WGS 84 ellipsoid at a place (degrees),
/// between the four nodes around it; none outside the grid.
pub fn undulation(lat: f64, lon: f64) -> Option<f64> {
    if !(SOUTH..=NORTH).contains(&lat) || !(WEST..=EAST).contains(&lon) {
        return None;
    }
    let (fr, fc) = ((lat - SOUTH) * PER_DEGREE, (lon - WEST) * PER_DEGREE);
    let (r, c) = ((fr.floor() as usize).min(ROWS - 2), (fc.floor() as usize).min(COLS - 2));
    let (t, u) = (fr - r as f64, fc - c as f64);
    let south = node(r, c) * (1.0 - u) + node(r, c + 1) * u;
    let north = node(r + 1, c) * (1.0 - u) + node(r + 1, c + 1) * u;
    Some(south * (1.0 - t) + north * t)
}
