//! Denoising: points far from their neighbours become low noise, and noise
//! can be hidden from the view.

use alidian_core::analysis::{run, Job, MemoryCloud};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use serde_json::{json, Value};

/// A 20 by 20 m surface, a point every 20 cm, gently rolling; and points floating above it.
fn surface(floaters: &[[f64; 3]]) -> (Vec<[f64; 3]>, Built) {
    let mut points: Vec<[f64; 3]> = Vec::new();
    for i in 0..100 {
        for j in 0..100 {
            let (x, y) = (f64::from(i) * 0.2, f64::from(j) * 0.2);
            points.push([x, y, 0.3 * (x * 0.3).sin() + 0.2 * (y * 0.2).cos()]);
        }
    }
    points.extend_from_slice(floaters);
    let built = octree::build(&mut MemSource::new(points.clone()), &BuildOpts::default(), &mut |_| {}).unwrap();
    (points, built)
}

/// The original indices of the points an outcome makes noise.
fn noise(built: &Built, job: &Job) -> Vec<u32> {
    let cloud = MemoryCloud::new(&built.tree, &built.chunks);
    let outcome = run(job, &cloud, &mut |_| {}).unwrap();
    let mut out: Vec<u32> = outcome.changes.each().flat_map(|(node, places, new)| places.iter().zip(new).filter(|(_, c)| **c == 7).map(move |(at, _)| built.chunks[node as usize].index[*at as usize])).collect();
    out.sort_unstable();
    out
}

fn job() -> Job {
    Job::Denoise { k: 8, sigma: 2.5, radius: 1.0 }
}

#[test]
fn isolated_points_become_noise() {
    let floaters = [[3.0, 4.0, 6.0], [10.0, 10.0, 9.5], [17.5, 2.0, -5.0], [5.0, 18.0, 3.0], [12.0, 7.0, 25.0]];
    let (points, built) = surface(&floaters);
    let found = noise(&built, &job());
    let want: Vec<u32> = (points.len() - floaters.len()..points.len()).map(|i| i as u32).collect();
    assert_eq!(found, want);
}

#[test]
fn a_dense_surface_keeps_every_point() {
    let (_, built) = surface(&[]);
    assert!(noise(&built, &job()).is_empty(), "edges and slopes are not noise");
    let cloud = MemoryCloud::new(&built.tree, &built.chunks);
    let outcome = run(&job(), &cloud, &mut |_| {}).unwrap();
    assert!(outcome.message.contains("No points"), "{}", outcome.message);
}

#[test]
fn noise_can_be_hidden() {
    let (_, mut built) = surface(&[[3.0, 4.0, 6.0]]);
    for chunk in &mut built.chunks {
        chunk.class = chunk.index.iter().map(|i| if *i == 10_000 { 7 } else { 2 }).collect();
    }
    let mut s = Session::new();
    s.scene_open("surface.las", built.tree.clone());
    assert!(s.cpu_point_shows([3.0, 4.0, 6.0], 7));
    s.run("view.hide_noise", &json!({ "on": true })).unwrap();
    assert!(s.needs_cpu_clip(), "points go to the GPU through the filter");
    assert!(!s.cpu_point_shows([3.0, 4.0, 6.0], 7) && !s.cpu_point_shows([3.0, 4.0, 6.0], 18));
    assert!(s.cpu_point_shows([3.0, 4.0, 0.0], 2));
    let look: Value = serde_json::from_str(&s.snapshot("clip")).unwrap();
    assert_eq!(look["hide_noise"], true);
    s.run("view.hide_noise", &Value::Null).unwrap();
    assert!(s.cpu_point_shows([3.0, 4.0, 6.0], 7), "the switch turns it back");
}
