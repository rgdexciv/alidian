use alidian_core::synth::terrain;

#[test]
fn terrain_makes_exactly_n_points() {
    for n in [0u32, 1, 63, 64, 65, 100_000] {
        let tiles = terrain(n, 8, 7);
        assert_eq!(tiles.len(), 64);
        let total: usize = tiles.iter().map(|t| t.pos.len()).sum();
        assert_eq!(total, n as usize, "asked for {n}");
        for t in &tiles {
            assert_eq!(t.rgba.len(), t.pos.len());
            assert_eq!(t.aux.len(), t.pos.len());
        }
    }
}

#[test]
fn terrain_points_sit_inside_their_tile() {
    let tiles = terrain(20_000, 4, 1);
    for t in &tiles {
        for p in &t.pos {
            assert!(p.iter().all(|v| v.is_finite()));
            assert!(p[0] >= t.base[0] && p[0] <= t.base[0] + t.size, "x {} outside tile at {}", p[0], t.base[0]);
            assert!(p[1] >= t.base[1] && p[1] <= t.base[1] + t.size, "y {} outside tile at {}", p[1], t.base[1]);
        }
    }
}

#[test]
fn terrain_is_repeatable() {
    let a = terrain(5_000, 4, 42);
    let b = terrain(5_000, 4, 42);
    let c = terrain(5_000, 4, 43);
    assert_eq!(a[3].pos, b[3].pos);
    assert_ne!(a[3].pos, c[3].pos);
}

#[test]
fn terrain_with_zero_tiles_per_side_is_one_tile() {
    let tiles = terrain(10, 0, 1);
    assert_eq!(tiles.len(), 1);
    assert_eq!(tiles[0].pos.len(), 10);
}
