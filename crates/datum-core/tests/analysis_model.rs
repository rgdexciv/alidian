//! The analysis model: grids, neighbours, and every point of a cloud.

use datum_core::analysis::{Cloud, Grid, MemoryCloud, Near};
use datum_core::io::MemSource;
use datum_core::octree::{self, BuildOpts};
use glam::DVec3;

#[test]
fn a_grid_holds_and_exports_its_cells() {
    let mut g = Grid::new([10.0, 20.0], [13.0, 22.0], 1.0).unwrap();
    assert_eq!((g.cols, g.rows), (3, 2));
    g.set(0, 0, 1.5);
    g.set(2, 1, 4.0);
    assert_eq!(g.at(10.5, 20.5), Some(1.5));
    assert_eq!(g.at(12.9, 21.9), Some(4.0));
    assert_eq!(g.at(11.5, 20.5), None, "nothing known there");
    assert_eq!(g.at(9.0, 20.5), None, "off the grid");
    assert_eq!(g.centre(2, 1), [12.5, 21.5]);
    let s = g.stats();
    assert_eq!((s.cells, s.min, s.max, s.mean), (2, 1.5, 4.0, 2.75));
    assert_eq!(g.to_ascii(), "ncols 3\nnrows 2\nxllcorner 10\nyllcorner 20\ncellsize 1\nNODATA_value -9999\n-9999 -9999 4.000\n1.500 -9999 -9999\n");
}

#[test]
fn a_grid_too_big_or_without_a_size_is_refused() {
    assert!(Grid::new([0.0, 0.0], [1e6, 1e6], 0.1).unwrap_err().contains("cells"));
    assert!(Grid::new([0.0, 0.0], [1.0, 1.0], 0.0).is_err());
    assert!(Grid::new([0.0, 0.0], [f64::NAN, 1.0], 1.0).is_err());
}

/// A repeatable spread of points.
fn scatter(n: usize) -> Vec<DVec3> {
    let mut seed = 12345u64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..n).map(|_| DVec3::new(next() * 20.0, next() * 20.0, next() * 4.0)).collect()
}

#[test]
fn near_matches_brute_force() {
    let points = scatter(3000);
    let near = Near::build(&points, 0.8);
    for q in scatter(40).iter().map(|p| *p + DVec3::new(0.3, -0.2, 0.1)) {
        let mut want: Vec<usize> = (0..points.len()).filter(|i| (points[*i] - q).length() <= 1.3).collect();
        want.sort_unstable();
        assert_eq!(near.within(q, 1.3), want);
        let mut all: Vec<(usize, f64)> = points.iter().enumerate().map(|(i, p)| (i, (*p - q).length())).collect();
        all.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let got = near.nearest(q, 6);
        assert_eq!(got.iter().map(|(i, _)| *i).collect::<Vec<_>>(), all.iter().take(6).map(|(i, _)| *i).collect::<Vec<_>>());
    }
    assert!(Near::build(&[], 1.0).nearest(DVec3::ZERO, 3).is_empty());
}

#[test]
fn a_memory_cloud_gives_every_point_in_world_coordinates() {
    let points: Vec<[f64; 3]> = (0..5000).map(|i| [512_000.0 + f64::from(i % 70), 4_649_000.0 + f64::from(i / 70), 100.0 + f64::from(i % 7) * 0.1]).collect();
    let built = octree::build(&mut MemSource::new(points.clone()), &BuildOpts::default(), &mut |_| {}).unwrap();
    let cloud = MemoryCloud { origin: built.tree.origin, chunks: &built.chunks };
    assert_eq!(cloud.count(), 5000);
    let mut seen = vec![false; 5000];
    cloud.each(&mut |c| {
        for (w, i) in c.world.iter().zip(&c.index) {
            let want = points[*i as usize];
            assert!((0..3).all(|k| (w[k] - want[k]).abs() < 1e-3), "{w:?} {want:?}");
            seen[*i as usize] = true;
        }
        true
    });
    assert!(seen.iter().all(|s| *s));
}
