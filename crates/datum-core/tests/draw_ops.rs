use datum_core::draw::geom;
use datum_core::draw::ops::{merge_lines, union};
use glam::{DVec2, DVec3};

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn square(x: f64, y: f64, side: f64, z: f64) -> Vec<DVec3> {
    vec![v(x, y, z), v(x + side, y, z), v(x + side, y + side, z), v(x, y + side, z)]
}

fn plan_area(p: &[DVec3]) -> f64 {
    geom::area(&p.iter().map(|q| q.truncate()).collect::<Vec<DVec2>>())
}

#[test]
fn lines_meeting_end_to_end_merge_in_either_direction() {
    let a = vec![v(0.0, 0.0, 1.0), v(5.0, 0.0, 1.0)];
    let b = vec![v(5.0, 0.0, 1.0), v(5.0, 5.0, 2.0)];
    assert_eq!(merge_lines(&a, &b, 0.1).unwrap(), [v(0.0, 0.0, 1.0), v(5.0, 0.0, 1.0), v(5.0, 5.0, 2.0)]);
    // The second drawn the other way round, and the pair given the other way round.
    let back: Vec<DVec3> = b.iter().rev().copied().collect();
    assert_eq!(merge_lines(&a, &back, 0.1).unwrap().len(), 3);
    assert_eq!(merge_lines(&back, &a, 0.1).unwrap(), [v(5.0, 5.0, 2.0), v(5.0, 0.0, 1.0), v(0.0, 0.0, 1.0)]);
    // Ends a hair apart are joined by a short segment.
    let near = vec![v(5.05, 0.0, 1.0), v(9.0, 0.0, 1.0)];
    assert_eq!(merge_lines(&a, &near, 0.1).unwrap().len(), 4);
    let far = vec![v(7.0, 0.0, 1.0), v(9.0, 0.0, 1.0)];
    let refused = merge_lines(&a, &far, 0.1).unwrap_err();
    assert!(refused.contains("2.00 m apart"), "{refused}");
}

#[test]
fn overlapping_polygons_union_and_apart_ones_are_refused() {
    let joined = union(&[square(0.0, 0.0, 4.0, 1.0), square(2.0, 2.0, 4.0, 1.0)]).unwrap();
    assert!((plan_area(&joined) - 28.0).abs() < 1e-9, "16 + 16 - 4");
    assert!(joined.iter().all(|p| (p.z - 1.0).abs() < 1e-9), "heights come from the outlines");
    // Clockwise and anticlockwise outlines join alike.
    let mut clockwise = square(2.0, 2.0, 4.0, 1.0);
    clockwise.reverse();
    assert!((plan_area(&union(&[square(0.0, 0.0, 4.0, 1.0), clockwise]).unwrap()) - 28.0).abs() < 1e-9);

    let apart = union(&[square(0.0, 0.0, 1.0, 0.0), square(5.0, 5.0, 1.0, 0.0)]).unwrap_err();
    assert!(apart.contains("do not touch"), "{apart}");
    // Four squares round a hole make a ring, which a polygon cannot hold.
    let ring = union(&[square(0.0, 0.0, 3.0, 0.0), square(3.0, 0.0, 3.0, 0.0), square(3.0, 3.0, 3.0, 0.0), vec![v(0.0, 3.0, 0.0), v(3.0, 3.0, 0.0), v(3.0, 6.0, 0.0), v(0.0, 6.0, 0.0)], square(1.0, 1.0, 0.5, 0.0)]);
    assert!(ring.is_ok(), "no hole when the middle is covered");
    let holed = union(&[vec![v(0.0, 0.0, 0.0), v(6.0, 0.0, 0.0), v(6.0, 2.0, 0.0), v(0.0, 2.0, 0.0)], vec![v(0.0, 4.0, 0.0), v(6.0, 4.0, 0.0), v(6.0, 6.0, 0.0), v(0.0, 6.0, 0.0)], vec![v(0.0, 0.0, 0.0), v(2.0, 0.0, 0.0), v(2.0, 6.0, 0.0), v(0.0, 6.0, 0.0)], vec![v(4.0, 0.0, 0.0), v(6.0, 0.0, 0.0), v(6.0, 6.0, 0.0), v(4.0, 6.0, 0.0)]]);
    assert!(holed.unwrap_err().contains("hole"));
}
