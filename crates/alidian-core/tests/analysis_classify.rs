//! Classification: ground by a progressive morphological filter, and what
//! stands on it by its height and shape.

use alidian_core::analysis::classify::eigen_sym3;
use alidian_core::analysis::{run, Job, MemoryCloud};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Part {
    Ground,
    Tree,
    Roof,
    Wall,
}

/// A repeatable spread of numbers in 0..1.
fn noise(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

/// A 60 by 60 m site on a 5% slope: ground every half metre, five trees,
/// and a 10 by 8 m house with a flat roof 5 m up.
fn site() -> (Vec<[f64; 3]>, Vec<Part>) {
    let ground = |x: f64, _y: f64| 0.05 * x;
    let house = ([20.0, 30.0], [30.0, 38.0]);
    let in_house = |x: f64, y: f64| x >= house.0[0] && x <= house.1[0] && y >= house.0[1] && y <= house.1[1];
    let (mut points, mut parts) = (Vec::new(), Vec::new());
    let mut seed = 7u64;
    for i in 0..120 {
        for j in 0..120 {
            let (x, y) = (f64::from(i) * 0.5 + 0.1, f64::from(j) * 0.5 + 0.1);
            if !in_house(x, y) {
                points.push([x, y, ground(x, y) + 0.02 * (noise(&mut seed) - 0.5)]);
                parts.push(Part::Ground);
            }
        }
    }
    for [cx, cy, top] in [[8.0, 8.0, 7.0], [45.0, 12.0, 6.0], [50.0, 50.0, 8.0], [10.0, 50.0, 5.0], [40.0, 30.0, 6.5]] {
        for _ in 0..400 {
            let (a, r) = (noise(&mut seed) * std::f64::consts::TAU, 1.8 * noise(&mut seed).sqrt());
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            points.push([x, y, ground(x, y) + 2.5 + (top - 2.5) * noise(&mut seed)]);
            parts.push(Part::Tree);
        }
    }
    let floor = ground(25.0, 34.0);
    for i in 0..=20 {
        for j in 0..=16 {
            points.push([house.0[0] + f64::from(i) * 0.5, house.0[1] + f64::from(j) * 0.5, floor + 5.0]);
            parts.push(Part::Roof);
        }
    }
    for k in 0..=20 {
        for h in 5..10 {
            let z = floor + f64::from(h) * 0.5;
            for (x, y) in [(house.0[0] + f64::from(k) * 0.5, house.0[1]), (house.0[0] + f64::from(k) * 0.5, house.1[1])] {
                points.push([x, y, z]);
                parts.push(Part::Wall);
            }
        }
    }
    (points, parts)
}

/// The class each point ends with, by its place in the source.
fn classify(points: &[[f64; 3]]) -> Vec<u8> {
    let built = octree::build(&mut MemSource::new(points.to_vec()), &BuildOpts::default(), &mut |_| {}).unwrap();
    let outcome = run(&Job::Classify { cell: 1.0, slope: 0.3, window: 33.0, tolerance: 0.3 }, &MemoryCloud::new(&built.tree, &built.chunks), &mut |_| {}).unwrap();
    let mut classes = vec![0u8; points.len()];
    for chunk in &built.chunks {
        for (at, i) in chunk.index.iter().enumerate() {
            classes[*i as usize] = chunk.class.get(at).copied().unwrap_or(0);
        }
    }
    for (node, places, new) in outcome.changes.each() {
        for (at, class) in places.iter().zip(new) {
            let i = built.chunks[node as usize].index[*at as usize];
            classes[i as usize] = *class;
        }
    }
    classes
}

fn share(classes: &[u8], parts: &[Part], part: Part, ok: &[u8]) -> f64 {
    let of: Vec<u8> = classes.iter().zip(parts).filter(|(_, p)| **p == part).map(|(c, _)| *c).collect();
    of.iter().filter(|c| ok.contains(c)).count() as f64 / of.len().max(1) as f64
}

#[test]
fn a_hill_with_trees_and_a_house_is_classified() {
    let (points, parts) = site();
    let classes = classify(&points);
    let tally: HashMap<Part, f64> = [
        (Part::Ground, share(&classes, &parts, Part::Ground, &[2])),
        (Part::Tree, share(&classes, &parts, Part::Tree, &[3, 4, 5])),
        (Part::Roof, share(&classes, &parts, Part::Roof, &[6])),
        (Part::Wall, share(&classes, &parts, Part::Wall, &[6])),
    ]
    .into_iter()
    .collect();
    assert!(tally[&Part::Ground] > 0.97, "{tally:?}");
    assert!(tally[&Part::Tree] > 0.9, "{tally:?}");
    assert!(tally[&Part::Roof] > 0.9, "{tally:?}");
    assert!(tally[&Part::Wall] > 0.7, "{tally:?}");
}

#[test]
fn a_flat_cloud_is_all_ground() {
    let points: Vec<[f64; 3]> = (0..2500).map(|i| [f64::from(i % 50) * 0.4, f64::from(i / 50) * 0.4, 12.0]).collect();
    assert!(classify(&points).iter().all(|c| *c == 2));
}

#[test]
fn symmetric_eigenvalues_are_found() {
    let e = eigen_sym3([[2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 1.0]]);
    assert!((e[0] - 3.0).abs() < 1e-9 && (e[1] - 2.0).abs() < 1e-9 && (e[2] - 1.0).abs() < 1e-9, "{e:?}");
    // A rotated diagonal keeps its eigenvalues.
    let e = eigen_sym3([[2.5, 0.5, 0.0], [0.5, 2.5, 0.0], [0.0, 0.0, 0.1]]);
    assert!((e[0] - 3.0).abs() < 1e-9 && (e[1] - 2.0).abs() < 1e-9 && (e[2] - 0.1).abs() < 1e-9, "{e:?}");
}

