use alidian_core::draw::geom::{self, Cut};
use glam::{DVec2, DVec3};

fn v(x: f64, y: f64, z: f64) -> DVec3 {
    DVec3::new(x, y, z)
}

fn area_of(points: &[DVec2], triangles: &[[usize; 3]]) -> f64 {
    triangles.iter().map(|t| ((points[t[1]] - points[t[0]]).perp_dot(points[t[2]] - points[t[0]])).abs() / 2.0).sum()
}

#[test]
fn concave_polygons_are_filled_by_ear_clipping() {
    // An L: 3 x 3 square with its upper right 2 x 2 taken out.
    let l = [DVec2::new(0.0, 0.0), DVec2::new(3.0, 0.0), DVec2::new(3.0, 1.0), DVec2::new(1.0, 1.0), DVec2::new(1.0, 3.0), DVec2::new(0.0, 3.0)];
    let tris = geom::triangulate(&l);
    assert_eq!(tris.len(), 4);
    assert!((area_of(&l, &tris) - 5.0).abs() < 1e-9);
    assert!((geom::area(&l) - 5.0).abs() < 1e-9);
    // Either winding, the same.
    let mut back = l;
    back.reverse();
    assert!((area_of(&back, &geom::triangulate(&back)) - 5.0).abs() < 1e-9);
    assert!(geom::triangulate(&l[..2]).is_empty(), "two points fill nothing");
}

#[test]
fn an_arc_passes_through_its_three_points_within_tolerance() {
    let (a, mid, b) = (v(10.0, 0.0, 1.0), v(0.0, 10.0, 2.0), v(-10.0, 0.0, 3.0));
    let pts = geom::arc(a, mid, b, 0.05).unwrap();
    assert_eq!(pts.first().copied(), Some(a));
    assert_eq!(pts.last().copied(), Some(b));
    for w in pts.windows(2) {
        // Chord error: radius minus the distance from the centre to the chord's middle.
        let middle = (w[0] + w[1]).truncate() / 2.0;
        assert!(10.0 - middle.length() <= 0.05 + 1e-9, "chord too far from the circle");
    }
    assert!(pts.iter().all(|p| (p.truncate().length() - 10.0).abs() < 1e-9), "every vertex on the circle");
    assert!(pts.iter().any(|p| (p.truncate() - mid.truncate()).length() < 0.6), "it goes by the middle point");
    assert!((pts[pts.len() / 2].z - 2.0).abs() < 0.2, "height follows along the arc");
    let finer = geom::arc(a, mid, b, 0.005).unwrap();
    assert!(finer.len() > pts.len(), "a finer tolerance gives more vertices");
}

#[test]
fn three_points_on_a_line_are_no_arc() {
    assert!(geom::arc(v(0.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(2.0, 2.0, 0.0), 0.05).is_err());
    assert!(geom::arc(v(0.0, 0.0, 0.0), v(0.0, 0.0, 5.0), v(1.0, 0.0, 0.0), 0.05).is_err(), "two points at one place in plan");
}

#[test]
fn a_spline_passes_through_every_clicked_point() {
    let clicks = [v(0.0, 0.0, 0.0), v(10.0, 5.0, 1.0), v(20.0, 0.0, 2.0), v(30.0, 8.0, 1.0)];
    let pts = geom::spline(&clicks, 0.02);
    for c in clicks {
        assert!(pts.iter().any(|p| (*p - c).length() < 1e-9), "{c:?} is on the curve");
    }
    assert!(pts.len() > 20);
    assert_eq!(geom::spline(&clicks[..1], 0.02), clicks[..1], "one point is a point");
}

#[test]
fn offset_keeps_heights_and_distance() {
    let line = [v(0.0, 0.0, 1.0), v(10.0, 0.0, 2.0), v(10.0, 10.0, 3.0)];
    let left = geom::offset(&line, 1.0, false).unwrap();
    assert_eq!(left.len(), 3);
    assert!((left[0] - v(0.0, 1.0, 1.0)).length() < 1e-9, "{:?}", left[0]);
    assert!((left[1] - v(9.0, 1.0, 2.0)).length() < 1e-9, "the corner is mitred: {:?}", left[1]);
    assert!((left[2] - v(9.0, 10.0, 3.0)).length() < 1e-9);
    let right = geom::offset(&line, -1.0, false).unwrap();
    assert!((right[1] - v(11.0, -1.0, 2.0)).length() < 1e-9);

    let square = [v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 4.0, 0.0), v(0.0, 4.0, 0.0)];
    let grown = geom::offset(&square, -1.0, true).unwrap();
    let flat: Vec<DVec2> = grown.iter().map(|p| p.truncate()).collect();
    assert!((geom::area(&flat) - 36.0).abs() < 1e-9, "a square grown by 1 m each side");
}

#[test]
fn offset_too_far_inward_is_refused() {
    let square = [v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 4.0, 0.0), v(0.0, 4.0, 0.0)];
    assert!(geom::offset(&square, 2.5, true).is_err(), "more than half the width turns it inside out");
    assert!(geom::offset(&square, 1.0, true).is_ok());
}

#[test]
fn cutting_a_polygon_twice_crossed_gives_two_covering_it() {
    let square = [v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 4.0, 0.0), v(0.0, 4.0, 0.0)];
    let Cut::Two(a, b) = geom::cut_polygon(&square, v(2.0, -1.0, 0.0), v(2.0, 5.0, 0.0)) else {
        panic!("a line straight across cuts it in two");
    };
    let area = |p: &[DVec3]| geom::area(&p.iter().map(|q| q.truncate()).collect::<Vec<_>>());
    assert!((area(&a) - 8.0).abs() < 1e-9 && (area(&b) - 8.0).abs() < 1e-9);
    assert!(matches!(geom::cut_polygon(&square, v(2.0, -1.0, 0.0), v(2.0, 2.0, 0.0)), Cut::Crossings(1)), "ending inside crosses once");
    assert!(matches!(geom::cut_polygon(&square, v(5.0, 0.0, 0.0), v(5.0, 4.0, 0.0)), Cut::Crossings(0)));
}

#[test]
fn a_line_is_split_where_it_is_cut() {
    let line = [v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0), v(10.0, 10.0, 0.0)];
    let (first, second) = geom::split_polyline(&line, v(10.0, 4.0, 0.0)).unwrap();
    assert_eq!(first, [v(0.0, 0.0, 0.0), v(10.0, 0.0, 0.0), v(10.0, 4.0, 0.0)]);
    assert_eq!(second, [v(10.0, 4.0, 0.0), v(10.0, 10.0, 0.0)]);
    assert!(geom::split_polyline(&line, v(0.0, 0.0, 0.0)).is_none(), "an end is no place to cut");
}

#[test]
fn flatten_to_a_plane_fits_the_selection() {
    let on_plane = |x: f64, y: f64| 0.5 * x - 0.25 * y + 3.0;
    let pts: Vec<DVec3> = [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0), (4.0, 4.0), (2.0, 1.0)].iter().map(|&(x, y)| v(x, y, on_plane(x, y))).collect();
    let (a, b, c) = geom::fit_plane(&pts).unwrap();
    assert!((a - 0.5).abs() < 1e-9 && (b + 0.25).abs() < 1e-9 && (c - 3.0).abs() < 1e-9);
    assert!(geom::fit_plane(&pts[..2]).is_none(), "two points fix no plane");
    assert!(geom::fit_plane(&[v(0.0, 0.0, 0.0), v(1.0, 1.0, 0.0), v(2.0, 2.0, 1.0)]).is_none(), "nor three on a line");
}

#[test]
fn the_z_strip_follows_chainage_in_plan() {
    let line = [v(0.0, 0.0, 5.0), v(3.0, 4.0, 6.0), v(3.0, 10.0, 4.0)];
    assert_eq!(geom::chainage(&line), [0.0, 5.0, 11.0]);
}

#[test]
fn self_crossing_outlines_are_found() {
    let bow = [v(0.0, 0.0, 0.0), v(4.0, 4.0, 0.0), v(4.0, 0.0, 0.0), v(0.0, 4.0, 0.0)];
    assert!(geom::self_crossing(&bow, true));
    let square = [v(0.0, 0.0, 0.0), v(4.0, 0.0, 0.0), v(4.0, 4.0, 0.0), v(0.0, 4.0, 0.0)];
    assert!(!geom::self_crossing(&square, true));
    assert!(!geom::self_crossing(&bow[..3], false), "an open path that does not cross itself");
}

#[test]
fn repeated_vertices_are_dropped() {
    let pts = [v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(1.0, 0.0, 1e-9), v(2.0, 0.0, 0.0)];
    assert_eq!(geom::dedup(&pts, 1e-6), [v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0), v(2.0, 0.0, 0.0)]);
}
