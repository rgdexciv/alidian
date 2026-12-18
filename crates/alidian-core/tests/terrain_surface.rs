//! A grid shown in the 3D view: a mesh over its cells, coloured by height
//! with the ramp, no triangle across a hole, and coarser when the grid is big.

use alidian_core::analysis::surface::mesh;
use alidian_core::analysis::{Grid, NamedGrid, Outcome};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use serde_json::{json, Value};

fn ramp() -> [[u8; 4]; 256] {
    let mut t = [[0u8; 4]; 256];
    for (i, c) in t.iter_mut().enumerate() {
        *c = [i as u8, 0, 255 - i as u8, 255];
    }
    t
}

fn grid(cols: usize, rows: usize, value: impl Fn(usize, usize) -> f32) -> Grid {
    let mut g = Grid::new([100.0, 200.0], [100.0 + cols as f64, 200.0 + rows as f64], 1.0).unwrap();
    for r in 0..rows {
        for c in 0..cols {
            g.set(c, r, value(c, r));
        }
    }
    g
}

#[test]
fn a_mesh_follows_its_grid() {
    let g = grid(4, 3, |c, r| (c + 10 * r) as f32);
    let m = mesh(&g, &ramp(), 512);
    assert_eq!(m.pos.len(), 12);
    assert_eq!(m.index.len(), 3 * 2 * 3 * 2, "two triangles a square of four vertices");
    assert!(m.index.iter().all(|i| (*i as usize) < m.pos.len()));
    // Vertices sit at the cells' middles, at their heights.
    let world: Vec<[f64; 3]> = m.pos.iter().map(|p| [m.base[0] + f64::from(p[0]), m.base[1] + f64::from(p[1]), m.base[2] + f64::from(p[2])]).collect();
    assert!(world.iter().any(|w| (w[0] - 100.5).abs() < 1e-6 && (w[1] - 200.5).abs() < 1e-6 && w[2].abs() < 1e-6));
    assert!(world.iter().any(|w| (w[0] - 103.5).abs() < 1e-6 && (w[1] - 202.5).abs() < 1e-6 && (w[2] - 23.0).abs() < 1e-6));
    // The lowest is the ramp's start, the highest its end (shaded, never brighter).
    let low = world.iter().position(|w| w[2].abs() < 1e-6).unwrap();
    let high = world.iter().position(|w| (w[2] - 23.0).abs() < 1e-6).unwrap();
    assert!(m.rgba[low][2] > m.rgba[low][0] && m.rgba[high][0] > m.rgba[high][2]);
}

#[test]
fn a_mesh_skips_holes() {
    let middle = grid(3, 3, |c, r| if (c, r) == (1, 1) { f32::NAN } else { 1.0 });
    let m = mesh(&middle, &ramp(), 512);
    assert_eq!(m.pos.len(), 8);
    assert!(m.index.is_empty(), "every square touches the hole");
    let corner = grid(3, 3, |c, r| if (c, r) == (0, 0) { f32::NAN } else { 1.0 });
    assert_eq!(mesh(&corner, &ramp(), 512).index.len(), 3 * 2 * 3);
    let empty = grid(3, 3, |_, _| f32::NAN);
    assert!(mesh(&empty, &ramp(), 512).pos.is_empty());
}

#[test]
fn a_big_grid_is_shown_coarser() {
    let g = grid(2000, 1000, |c, r| (c % 7 + r % 5) as f32);
    let m = mesh(&g, &ramp(), 512);
    assert_eq!(m.pos.len(), 500 * 250, "blocks of 4 by 4 cells");
    assert!(m.pos.len() <= 512 * 512);
}

#[test]
fn a_result_grid_is_shown_and_hidden() {
    let mut s = Session::new();
    let points: Vec<[f64; 3]> = (0..400).map(|i| [100.0 + f64::from(i % 20), 200.0 + f64::from(i / 20), 0.0]).collect();
    let built = octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    s.run("analysis.run", &json!({ "scene": scene, "job": { "kind": "summary" } })).unwrap();
    let job = s.take_analyses()[0].0;
    let outcome = Outcome { message: "A grid.".into(), grids: vec![NamedGrid { name: "DTM".into(), grid: grid(4, 3, |c, r| (c + r) as f32) }], ..Outcome::default() };
    s.analysis_done(job, &serde_json::to_string(&outcome).unwrap()).unwrap();
    assert!(s.surface_draw().is_none());
    let key = s.surface_key();
    s.run("analysis.show", &json!({ "result": 1, "grid": 0 })).unwrap();
    assert_ne!(s.surface_key(), key, "the view knows to take the new surface");
    let (m, _) = s.surface_draw().unwrap();
    assert_eq!(m.pos.len(), 12);
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert_eq!(topic["shown"], json!([1, 0]));
    assert!(s.run("analysis.show", &json!({ "result": 1, "grid": 5 })).is_err());
    s.run("analysis.hide", &Value::Null).unwrap();
    assert!(s.surface_draw().is_none());
    s.run("analysis.show", &json!({ "result": 1 })).unwrap();
    s.run("analysis.remove", &json!({ "result": 1 })).unwrap();
    assert!(s.surface_draw().is_none(), "a removed result's surface goes with it");
}
