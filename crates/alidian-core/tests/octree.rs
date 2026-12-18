use alidian_core::camera::Camera;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built, LodView, NONE};
use glam::Vec3;
use std::collections::HashSet;

struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `n` points spread through a box 100 x 60 x 20 m whose corner is at `corner`.
fn cloud(n: usize, corner: [f64; 3], seed: u64) -> Vec<[f64; 3]> {
    let mut rng = Lcg(seed);
    (0..n).map(|_| [corner[0] + rng.unit() * 100.0, corner[1] + rng.unit() * 60.0, corner[2] + rng.unit() * 20.0]).collect()
}

fn build(points: Vec<[f64; 3]>, opts: &BuildOpts) -> Built {
    let mut src = MemSource::new(points);
    octree::build(&mut src, opts, &mut |_| {}).expect("the tree builds")
}

fn small() -> BuildOpts {
    BuildOpts { grid: 16, max_leaf: 500, max_depth: 12 }
}

#[test]
fn every_point_lands_in_exactly_one_node() {
    let n = 60_000;
    let built = build(cloud(n, [0.0; 3], 1), &small());
    assert_eq!(built.tree.total, n as u64);
    assert_eq!(built.chunks.len(), built.tree.nodes.len());
    assert!(built.tree.nodes.len() > 8, "a cloud this size splits");
    let mut seen = HashSet::new();
    for (node, chunk) in built.tree.nodes.iter().zip(&built.chunks) {
        assert_eq!(chunk.pos.len(), node.count as usize);
        assert_eq!(chunk.index.len(), chunk.pos.len());
        assert!(node.count > 0, "no empty nodes");
        for &i in &chunk.index {
            assert!(seen.insert(i), "point {i} is in two nodes");
        }
    }
    assert_eq!(seen.len(), n);
    assert!(seen.iter().all(|&i| (i as usize) < n));
}

#[test]
fn points_lie_inside_their_node_and_children_inside_their_parent() {
    let built = build(cloud(40_000, [0.0; 3], 2), &small());
    for (node, chunk) in built.tree.nodes.iter().zip(&built.chunks) {
        let slack = node.size * 1e-4;
        for p in &chunk.pos {
            for a in 0..3 {
                assert!(p[a] >= node.min[a] - slack && p[a] <= node.min[a] + node.size + slack, "point {p:?} is outside its node at {:?} size {}", node.min, node.size);
            }
        }
        for (octant, &child) in node.children.iter().enumerate() {
            if child == NONE {
                continue;
            }
            let c = &built.tree.nodes[child as usize];
            assert_eq!(c.level, node.level + 1);
            assert!((c.size - node.size * 0.5).abs() <= node.size * 1e-6);
            for a in 0..3 {
                let upper = octant >> a & 1 == 1;
                let want = if upper { node.min[a] + node.size * 0.5 } else { node.min[a] };
                assert!((c.min[a] - want).abs() <= node.size * 1e-6, "child corner is off on axis {a}");
            }
        }
    }
}

#[test]
fn a_node_that_was_split_keeps_one_point_per_cell() {
    let opts = small();
    let built = build(cloud(40_000, [0.0; 3], 3), &opts);
    for (node, chunk) in built.tree.nodes.iter().zip(&built.chunks) {
        if node.children.iter().all(|&c| c == NONE) {
            continue;
        }
        let mut cells = HashSet::new();
        for p in &chunk.pos {
            let cell = [0, 1, 2].map(|a| (((p[a] - node.min[a]) / node.size * opts.grid as f32) as u32).min(opts.grid - 1));
            assert!(cells.insert(cell), "two points share cell {cell:?}");
        }
    }
}

#[test]
fn the_root_alone_already_shows_the_whole_shape() {
    let built = build(cloud(80_000, [0.0; 3], 4), &small());
    let root = &built.chunks[0];
    for a in 0..3 {
        let lo = root.pos.iter().map(|p| p[a]).fold(f32::INFINITY, f32::min);
        let hi = root.pos.iter().map(|p| p[a]).fold(f32::NEG_INFINITY, f32::max);
        let full = built.tree.max[a] - built.tree.min[a];
        assert!(hi - lo > full * 0.9, "axis {a}: the root spans {} of {full}", hi - lo);
    }
}

#[test]
fn single_point_cloud_builds_one_node() {
    let built = build(vec![[5.0, 6.0, 7.0]], &small());
    assert_eq!(built.tree.nodes.len(), 1);
    assert_eq!(built.tree.nodes[0].count, 1);
    assert!(built.tree.nodes[0].size > 0.0 && built.tree.nodes[0].size.is_finite());
    assert_eq!(built.tree.total, 1);
}

#[test]
fn identical_points_stop_at_max_depth() {
    let opts = BuildOpts { grid: 16, max_leaf: 100, max_depth: 6 };
    let built = build(vec![[1.0, 2.0, 3.0]; 30_000], &opts);
    assert_eq!(built.tree.nodes.len(), 7, "one node per level, 0 to 6");
    let deepest = built.tree.nodes.iter().map(|n| n.level).max().unwrap();
    assert_eq!(deepest, 6);
    let total: u64 = built.tree.nodes.iter().map(|n| u64::from(n.count)).sum();
    assert_eq!(total, 30_000);
    assert!(built.tree.nodes.iter().all(|n| n.size.is_finite() && n.size > 0.0));
}

#[test]
fn empty_source_builds_empty_tree() {
    let built = build(Vec::new(), &small());
    assert!(built.tree.nodes.is_empty());
    assert!(built.chunks.is_empty());
    assert_eq!(built.tree.total, 0);
}

#[test]
fn survey_coordinates_get_a_nearby_whole_number_origin() {
    let corner = [512_345.678, 4_649_776.224, 118.5];
    let built = build(cloud(5_000, corner, 5), &small());
    for a in 0..3 {
        assert_eq!(built.tree.origin[a].fract(), 0.0, "the origin is a whole number");
        assert!((built.tree.origin[a] - corner[a]).abs() < 200.0);
    }
    for chunk in &built.chunks {
        assert!(chunk.pos.iter().flatten().all(|v| v.abs() < 300.0), "positions are small numbers near the origin");
    }
}

#[test]
fn colour_and_intensity_travel_with_their_points() {
    let points = cloud(3_000, [0.0; 3], 6);
    let rgb: Vec<[u8; 3]> = (0..points.len()).map(|i| [(i % 251) as u8, (i % 241) as u8, (i % 239) as u8]).collect();
    let intensity: Vec<u16> = (0..points.len()).map(|i| (i * 7 % 65536) as u16).collect();
    let mut src = MemSource::new(points).with_rgb(rgb.clone()).with_intensity(intensity.clone());
    let built = octree::build(&mut src, &small(), &mut |_| {}).unwrap();
    for chunk in &built.chunks {
        assert_eq!(chunk.rgb.len(), chunk.pos.len());
        assert_eq!(chunk.intensity.len(), chunk.pos.len());
        assert!(chunk.class.is_empty() && chunk.ret.is_empty());
        for (k, &i) in chunk.index.iter().enumerate() {
            assert_eq!(chunk.rgb[k], rgb[i as usize]);
            assert_eq!(chunk.intensity[k], intensity[i as usize]);
        }
    }
}

#[test]
fn progress_only_goes_forward_and_ends_at_one() {
    let mut src = MemSource::new(cloud(30_000, [0.0; 3], 7));
    let mut seen = Vec::new();
    octree::build(&mut src, &small(), &mut |p| seen.push(p)).unwrap();
    assert!(seen.len() > 3);
    assert!(seen.windows(2).all(|w| w[1] >= w[0]), "{seen:?}");
    assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)));
    assert_eq!(*seen.last().unwrap(), 1.0);
}

// --- choosing what to draw -------------------------------------------------

fn view_of(built: &Built, turn_away: bool) -> LodView {
    let mut cam = Camera::default();
    cam.fit(Vec3::from(built.tree.min), Vec3::from(built.tree.max));
    if turn_away {
        // Stand where the camera was and look the other way.
        let eye = cam.eye();
        cam.yaw += std::f32::consts::PI;
        cam.pitch = -cam.pitch;
        cam.target += eye - cam.eye();
    }
    LodView::new(&cam, 1.5, 900.0)
}

#[test]
fn select_with_room_for_everything_returns_every_node_in_view() {
    let built = build(cloud(40_000, [0.0; 3], 8), &small());
    let mut out = Vec::new();
    octree::select(&built.tree, &view_of(&built, false), u64::MAX, 0.0, &mut out);
    let unique: HashSet<u32> = out.iter().copied().collect();
    assert_eq!(unique.len(), out.len(), "no node twice");
    assert_eq!(out.len(), built.tree.nodes.len(), "the camera was fitted, so everything is in view");
}

#[test]
fn select_respects_budget() {
    let built = build(cloud(60_000, [0.0; 3], 9), &small());
    for budget in [0u64, 1, 500, 5_000, 20_000] {
        let mut out = Vec::new();
        octree::select(&built.tree, &view_of(&built, false), budget, 0.0, &mut out);
        let drawn: u64 = out.iter().map(|&i| u64::from(built.tree.nodes[i as usize].count)).sum();
        assert!(drawn <= budget, "budget {budget}, drew {drawn}");
        if budget >= u64::from(built.tree.nodes[0].count) {
            assert!(!out.is_empty(), "the root fits in a budget of {budget}");
        }
    }
}

#[test]
fn select_returns_parents_before_children() {
    let built = build(cloud(60_000, [0.0; 3], 10), &small());
    let mut out = Vec::new();
    octree::select(&built.tree, &view_of(&built, false), 30_000, 0.0, &mut out);
    assert_eq!(out[0], 0, "the root comes first");
    let place: std::collections::HashMap<u32, usize> = out.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    for (&node, &at) in &place {
        for &child in &built.tree.nodes[node as usize].children {
            if let Some(&child_at) = place.get(&child) {
                assert!(child_at > at, "child {child} is listed before its parent {node}");
            }
        }
    }
    // Nothing is listed whose parent is missing.
    let listed: HashSet<u32> = out.iter().copied().collect();
    let mut has_parent = HashSet::from([0u32]);
    for &node in &listed {
        has_parent.extend(built.tree.nodes[node as usize].children.iter().filter(|&&c| c != NONE));
    }
    assert!(listed.is_subset(&has_parent));
}

#[test]
fn select_skips_nodes_behind_camera() {
    let built = build(cloud(20_000, [0.0; 3], 11), &small());
    let mut out = vec![99];
    octree::select(&built.tree, &view_of(&built, true), u64::MAX, 0.0, &mut out);
    assert!(out.is_empty(), "nothing is in view, and the list is cleared first");
}

#[test]
fn select_drops_nodes_too_small_to_matter() {
    let built = build(cloud(60_000, [0.0; 3], 12), &small());
    let mut all = Vec::new();
    octree::select(&built.tree, &view_of(&built, false), u64::MAX, 0.0, &mut all);
    let mut coarse = Vec::new();
    octree::select(&built.tree, &view_of(&built, false), u64::MAX, 200.0, &mut coarse);
    assert!(!coarse.is_empty() && coarse.len() < all.len(), "{} of {}", coarse.len(), all.len());
    let deepest = |list: &[u32]| list.iter().map(|&i| built.tree.nodes[i as usize].level).max().unwrap();
    assert!(deepest(&coarse) < deepest(&all));
}

#[test]
fn select_on_an_empty_tree_is_empty() {
    let built = build(Vec::new(), &small());
    let mut cam = Camera::default();
    cam.fit(Vec3::ZERO, Vec3::ONE);
    let mut out = Vec::new();
    octree::select(&built.tree, &LodView::new(&cam, 1.5, 900.0), u64::MAX, 0.0, &mut out);
    assert!(out.is_empty());
}

#[test]
fn an_orthographic_view_selects_too() {
    let built = build(cloud(40_000, [0.0; 3], 13), &small());
    let mut cam = Camera::default();
    cam.ortho = true;
    cam.fit(Vec3::from(built.tree.min), Vec3::from(built.tree.max));
    let mut out = Vec::new();
    octree::select(&built.tree, &LodView::new(&cam, 1.5, 900.0), u64::MAX, 0.0, &mut out);
    assert_eq!(out.len(), built.tree.nodes.len());
}
