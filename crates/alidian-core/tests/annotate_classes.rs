//! Classes painted on points, stored by each point's place in its scan.

use alidian_core::annotate::classes::{decode, encode};

#[test]
fn runs_encode_and_decode_any_class_list() {
    let mut seed = 7u32;
    let mut rand = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        seed >> 16
    };
    let lists: Vec<Vec<u8>> = vec![
        Vec::new(),
        vec![0; 1000],
        (0..1000).map(|i| (i % 2) as u8).collect(),
        (0..5000).map(|i| if i % 700 < 400 { 3 } else { 0 }).collect(),
        (0..20_000).map(|_| (rand() % 4) as u8).collect(),
    ];
    for list in lists {
        let runs = encode(&list);
        assert!(runs.iter().all(|&(count, _)| count > 0));
        assert!(runs.windows(2).all(|w| w[0].1 != w[1].1), "neighbouring runs differ");
        assert_eq!(decode(&runs, list.len()).unwrap(), list);
    }
    assert_eq!(encode(&[5, 5, 5, 0, 0, 5]), vec![(3, 5), (2, 0), (1, 5)]);
    // Runs that do not add up to the scan's point count are refused.
    assert!(decode(&[(3, 1)], 4).is_err());
    assert!(decode(&[(3, 1), (u32::MAX, 2)], 4).is_err());
}

// --- painting the cloud ---------------------------------------------------------

mod draw_common;
use alidian_core::keymap::{ALT, SHIFT};
use alidian_core::nav::PointerKind;
use alidian_core::session::Session;
use draw_common::*;
use serde_json::json;

/// The yard's point at a whole place: its place in the yard's own order.
fn index_at(x: u32, y: u32) -> u32 {
    y * 21 + x
}

fn scene(s: &Session) -> u32 {
    s.scenes().next().unwrap().0
}

fn class_at(s: &Session, index: u32) -> Option<String> {
    s.painted_class(scene(s), index)
}

fn stroke(s: &mut Session, places: &[[f64; 3]], mods: u8) {
    let xy: Vec<(f32, f32)> = places.iter().map(|p| on_screen(s, *p)).collect();
    pointer(s, PointerKind::Down, xy[0], mods);
    for p in &xy[1..] {
        pointer(s, PointerKind::Move, *p, mods);
    }
    pointer(s, PointerKind::Up, *xy.last().unwrap(), mods);
    s.advance(500.0);
}

#[test]
fn a_brush_paints_only_points_under_it() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    assert!(key(&mut s, "k"));
    s.run("seg.radius", &json!({ "px": 12 })).unwrap();
    stroke(&mut s, &[at(3.0, 3.0, 0.0), at(8.0, 3.0, 0.0)], 0);
    for x in 3..=8 {
        assert_eq!(class_at(&s, index_at(x, 3)).as_deref(), Some("ground"), "({x}, 3) is under the stroke");
    }
    for (x, y) in [(3, 6), (12, 3), (8, 10)] {
        assert_eq!(class_at(&s, index_at(x, y)), None, "({x}, {y}) is not");
    }
    assert_eq!(steps(&s), ["Paint Ground"]);
}

#[test]
fn a_lasso_selects_points_inside_on_screen() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "vegetation" })).unwrap();
    assert!(key_with(&mut s, "K", SHIFT));
    stroke(&mut s, &[at(10.5, 10.5, 0.0), at(15.5, 10.5, 0.0), at(15.5, 14.5, 0.0), at(10.5, 14.5, 0.0)], 0);
    let painted: Vec<(u32, u32)> = (0..21).flat_map(|y| (0..21).map(move |x| (x, y))).filter(|(x, y)| class_at(&s, index_at(*x, *y)).is_some()).collect();
    let inside: Vec<(u32, u32)> = (11..=15).flat_map(|x| (11..=14).map(move |y| (x, y))).collect();
    assert_eq!(painted.len(), inside.len(), "{painted:?}");
    assert!(inside.iter().all(|p| painted.contains(p)));
}

#[test]
fn a_box_selects_the_points_in_its_rectangle() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "building" })).unwrap();
    assert!(key_with(&mut s, "k", ALT));
    stroke(&mut s, &[at(1.5, 1.5, 0.0), at(4.5, 3.5, 0.0)], 0);
    let painted = (0..21).flat_map(|y| (0..21).map(move |x| (x, y))).filter(|(x, y)| class_at(&s, index_at(*x, *y)).is_some()).count();
    assert_eq!(painted, 3 * 2);
}

#[test]
fn ground_only_painting_leaves_trees_alone() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key(&mut s, "k");
    s.run("seg.ground", &json!({ "mode": "only" })).unwrap();
    s.run("seg.radius", &json!({ "px": 30 })).unwrap();
    stroke(&mut s, &[at(5.0, 5.0, 0.0)], 0);
    assert_eq!(class_at(&s, index_at(5, 5)).as_deref(), Some("ground"));
    // The trunk's points stand above the ground: left alone.
    let trunk: Vec<Option<String>> = (0..30).map(|k| class_at(&s, 441 + k)).collect();
    assert!(trunk[5..].iter().all(Option::is_none), "{trunk:?}");
}

#[test]
fn painting_is_one_step_and_undo_restores_the_old_classes() {
    let mut s = open();
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key(&mut s, "k");
    s.run("seg.radius", &json!({ "px": 12 })).unwrap();
    stroke(&mut s, &[at(3.0, 3.0, 0.0), at(8.0, 3.0, 0.0)], 0);
    s.run("label.pick", &json!({ "id": "vegetation" })).unwrap();
    stroke(&mut s, &[at(6.0, 3.0, 0.0), at(8.0, 3.0, 0.0)], 0);
    assert_eq!(class_at(&s, index_at(7, 3)).as_deref(), Some("vegetation"));
    assert_eq!(steps(&s), ["Paint Ground", "Paint Vegetation"]);
    ctrl(&mut s, "z");
    assert_eq!(class_at(&s, index_at(7, 3)).as_deref(), Some("ground"));
    ctrl(&mut s, "z");
    assert_eq!(class_at(&s, index_at(7, 3)), None);
    ctrl(&mut s, "y");
    assert_eq!(class_at(&s, index_at(7, 3)).as_deref(), Some("ground"));
}

#[test]
fn classes_are_stored_by_original_index_across_nodes() {
    // 300 by 300 points: split into many parts.
    let points: Vec<[f64; 3]> = (0..300).flat_map(|y| (0..300).map(move |x| at(f64::from(x) * 0.1, f64::from(y) * 0.1, 0.0))).collect();
    let mut s = open_points(points);
    s.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key_with(&mut s, "k", ALT);
    stroke(&mut s, &[at(10.05, 10.05, 0.0), at(12.95, 11.95, 0.0)], 0);
    let id = scene(&s);
    for y in 0..300u32 {
        for x in 0..300u32 {
            let want = (101..=129).contains(&x) && (101..=119).contains(&y);
            assert_eq!(s.painted_class(id, y * 300 + x).is_some(), want, "({x}, {y})");
        }
    }
}

#[test]
fn classes_survive_the_project_file() {
    let mut a = open();
    a.run("label.pick", &json!({ "id": "ground" })).unwrap();
    key(&mut a, "k");
    a.run("seg.radius", &json!({ "px": 12 })).unwrap();
    stroke(&mut a, &[at(3.0, 3.0, 0.0), at(8.0, 3.0, 0.0)], 0);
    let mut b = open();
    b.project_load(&a.project_json(), false).unwrap();
    for x in 3..=8 {
        assert_eq!(class_at(&b, index_at(x, 3)).as_deref(), Some("ground"));
    }
    assert_eq!(class_at(&b, index_at(3, 6)), None);
}

#[test]
fn sequence_frames_keep_their_original_point_order() {
    use alidian_core::io::MemSource;
    use alidian_core::octree::{self, BuildOpts};
    let pos: Vec<[f64; 3]> = (0..5000).map(|i| [f64::from(i % 100) * 0.3, f64::from(i / 100) * 0.3, f64::from(i % 7) * 0.1]).collect();
    let built = octree::build(&mut MemSource::new(pos.clone()), &BuildOpts::default(), &mut |_| {}).unwrap();
    for points in &built.chunks {
        for (p, &i) in points.pos.iter().zip(&points.index) {
            let want = pos[i as usize];
            let got = [0, 1, 2].map(|k| built.tree.origin[k] + f64::from(p[k]));
            assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-4), "point {i}");
        }
    }
}
