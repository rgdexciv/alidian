//! Breaklines traced where the ground's slope turns sharply.

use alidian_core::analysis::edges::breaklines;
use alidian_core::analysis::Grid;

fn grid(cols: usize, rows: usize, cell: f64, value: impl Fn(f64, f64) -> f64) -> Grid {
    let mut g = Grid::new([0.0, 0.0], [cols as f64 * cell, rows as f64 * cell], cell).unwrap();
    for r in 0..rows {
        for c in 0..cols {
            let [x, y] = g.centre(c, r);
            g.set(c, r, value(x, y) as f32);
        }
    }
    g
}

#[test]
fn a_ridge_is_traced_as_one_breakline() {
    let ridge = grid(40, 30, 0.5, |x, _| 5.0 - 0.5 * (x - 10.0).abs());
    let lines = breaklines(&ridge, 20.0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let line = &lines[0];
    assert!(line.iter().all(|p| (p[0] - 10.0).abs() < 0.6), "along the ridge: {line:?}");
    let ys: Vec<f64> = line.iter().map(|p| p[1]).collect();
    let span = ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
    // The ground is judged over a metre each way, so the line stops two metres short of the grid's edges.
    assert!(span > 10.0, "most of the ridge's 15 m: {span}");
    assert!(line.len() <= 4, "one cell wide, so straight: {} points", line.len());
    let rising = ys.windows(2).all(|w| w[1] > w[0]);
    let falling = ys.windows(2).all(|w| w[1] < w[0]);
    assert!(rising || falling, "the line runs one way, not doubling back: {ys:?}");
    assert!(line.iter().all(|p| (p[2] - (5.0 - 0.5 * (p[0] - 10.0).abs())).abs() < 0.3), "at the ground's height");
}

#[test]
fn a_plane_and_gentle_hills_have_no_breaklines() {
    assert!(breaklines(&grid(40, 30, 0.5, |x, y| 0.1 * x + 0.05 * y), 20.0).is_empty());
    assert!(breaklines(&grid(40, 30, 0.5, |x, y| (x * 0.2).sin() + (y * 0.15).cos()), 20.0).is_empty());
}
