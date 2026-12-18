//! What the Drawing block's review found, each pinned by a test.

mod draw_common;
use alidian_core::draw::geom::{self, Cut};
use alidian_core::keymap::{CTRL, SHIFT};
use alidian_core::nav::PointerKind;
use alidian_core::session::Session;
use draw_common::*;
use glam::{DVec2, DVec3};
use serde_json::{json, Value};

#[test]
fn the_ground_under_a_place_is_found_without_reading_every_point() {
    // 200 by 300 m, a point every 25 cm: 960,000 points.
    let mut points = Vec::with_capacity(960_000);
    for i in 0..800 {
        for j in 0..1200 {
            points.push(at(f64::from(i) * 0.25, f64::from(j) * 0.25, 0.0));
        }
    }
    let s = open_points(points);
    let place = DVec2::new(CORNER[0] + 50.0, CORNER[1] + 60.0);
    assert_eq!(s.ground_at(place), Some(CORNER[2]));
    let started = std::time::Instant::now();
    for _ in 0..5 {
        s.ground_at(place);
    }
    let each = started.elapsed().as_secs_f64() * 1000.0 / 5.0;
    assert!(each < 25.0, "{each:.1} ms for the ground under one place");
}

#[test]
fn keys_typed_into_a_field_do_not_undo_the_drawing() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    assert!(!s.key("z", "KeyZ", CTRL, true), "Ctrl+Z belongs to the text field");
    assert!(!s.key("d", "KeyD", CTRL, true));
    assert_eq!(objects(&s).len(), 1);
    // The command list still opens from a field.
    assert!(s.key("k", "KeyK", CTRL, true));
}

#[test]
fn arcs_keep_millimetres_at_survey_coordinates() {
    let middle = DVec3::new(512_345.678, 4_649_123.456, 100.0);
    for radius in [0.15, 0.3, 1.0, 6.0] {
        let on = |deg: f64| middle + DVec3::new(radius * deg.to_radians().cos(), radius * deg.to_radians().sin(), 0.0);
        let arc = geom::arc(on(0.0), on(90.0), on(180.0), 0.001).unwrap();
        let worst = arc.iter().map(|p| ((p.truncate() - middle.truncate()).length() - radius).abs()).fold(0.0, f64::max);
        assert!(worst < 1e-6, "radius {radius}: {worst} m off the circle");
    }
}

#[test]
fn a_tiny_arc_is_refused_not_a_panic() {
    let a = DVec3::new(1.0, 1.0, 0.0);
    assert!(geom::arc(a, a + DVec3::new(1e-7, 1e-7, 0.0), a + DVec3::new(2e-7, 0.0, 0.0), 0.05).is_err());
}

#[test]
fn a_cut_that_runs_outside_a_concave_polygon_is_refused() {
    // A U: two prongs with a notch between them.
    let u = [(0.0, 0.0), (12.0, 0.0), (12.0, 10.0), (8.0, 10.0), (8.0, 4.0), (4.0, 4.0), (4.0, 10.0), (0.0, 10.0)].map(|(x, y)| DVec3::new(x, y, 0.0));
    // From the inside of one prong to the inside of the other, across the notch: two crossings, outside between.
    assert!(!matches!(geom::cut_polygon(&u, DVec3::new(2.0, 8.0, 0.0), DVec3::new(10.0, 8.0, 0.0)), Cut::Two(..)));
    // From outside, across the bottom: a proper cut.
    match geom::cut_polygon(&u, DVec3::new(6.0, -1.0, 0.0), DVec3::new(6.0, 5.0, 0.0)) {
        Cut::Two(a, b) => {
            let area = |p: &[DVec3]| geom::area(&p.iter().map(|q| q.truncate()).collect::<Vec<_>>()).abs();
            assert!((area(&a) + area(&b) - 96.0).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_line_is_cut_where_clicked_with_snapping_off() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    key(&mut s, "s");
    key(&mut s, "x");
    let (x, y) = on_screen(&s, at(5.0, 4.0, 0.0));
    click_xy(&mut s, (x, y + 3.0), 0);
    let all = objects(&s);
    assert_eq!(all.len(), 2, "{}", message(&s));
    assert_eq!(corner(&all[0], 1), corner(&all[1], 0));
    assert!((corner(&all[0], 1)[1] - at(0.0, 4.0, 0.0)[1]).abs() < 1e-6, "the cut lies on the line");
}

#[test]
fn edits_that_would_flatten_a_shape_are_refused() {
    let polygon = |corners: &[[f64; 3]]| {
        let mut s = open();
        key(&mut s, "o");
        for p in corners {
            click(&mut s, *p);
        }
        key(&mut s, "Enter");
        key(&mut s, "v");
        s
    };
    // A triangle whose corner is dragged onto its neighbour would be two corners: refused.
    let mut s = polygon(&[at(2.0, 2.0, 0.0), at(10.0, 2.0, 0.0), at(10.0, 10.0, 0.0)]);
    let before = objects(&s);
    drag_world(&mut s, at(10.0, 10.0, 0.0), at(10.0, 2.0, 0.0));
    assert_eq!(objects(&s), before, "the polygon is unchanged");
    assert!(message(&s).contains("three different corners"), "{}", message(&s));
    assert_eq!(steps(&s).len(), 1);
    // A square in the same case becomes a triangle: the repeated corner is taken out.
    let mut s = polygon(&[at(2.0, 2.0, 0.0), at(10.0, 2.0, 0.0), at(10.0, 10.0, 0.0), at(2.0, 10.0, 0.0)]);
    drag_world(&mut s, at(10.0, 10.0, 0.0), at(10.0, 2.0, 0.0));
    assert_eq!(objects(&s)[0]["corners"], 3);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Move corners"));

    // A line whose end is dragged onto its other end.
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 14.0, 0.0), at(12.0, 14.0, 0.0)]);
    key(&mut s, "v");
    drag_world(&mut s, at(12.0, 14.0, 0.0), at(2.0, 14.0, 0.0));
    assert_eq!(objects(&s)[0]["length"], 10.0);

    // Taking away the one corner that holds a polygon open.
    let mut s = open();
    key(&mut s, "o");
    for p in [at(2.0, 2.0, 0.0), at(8.0, 2.0, 0.0), at(14.0, 2.0, 0.0), at(8.0, 8.0, 0.0)] {
        click(&mut s, p);
    }
    key(&mut s, "Enter");
    key(&mut s, "v");
    click(&mut s, at(8.0, 8.0, 0.0));
    key(&mut s, "Delete");
    assert_eq!(objects(&s).len(), 1);
    assert_eq!(objects(&s)[0]["corners"], 4);
    assert!(!message(&s).is_empty());
}

#[test]
fn to_the_ground_uses_points_out_of_view() {
    // 300 by 300 m, a point every half metre.
    let mut points = Vec::new();
    for i in 0..=600 {
        for j in 0..=600 {
            points.push(at(f64::from(i) * 0.5, f64::from(j) * 0.5, 0.0));
        }
    }
    let mut s = open_points(points);
    let corners = [at(20.0, 20.0, 0.0), at(150.0, 30.0, 0.0), at(280.0, 280.0, 0.0), at(30.0, 250.0, 0.0), at(200.0, 120.0, 0.0), at(90.0, 170.0, 0.0)];
    draw_line(&mut s, &corners);
    s.run("draw.z_set", &json!({ "z": CORNER[2] + 7.0 })).unwrap();
    // Close in on the first corner: the others leave the view.
    s.camera.target = glam::Vec3::new((CORNER[0] + 20.0 - s.origin()[0]) as f32, (CORNER[1] + 20.0 - s.origin()[1]) as f32, 0.0);
    s.camera.dist = 6.0;
    s.update(W / H, H);
    s.run("draw.z_ground", &Value::Null).unwrap();
    let line = &objects(&s)[0];
    let heights: Vec<f64> = (0..corners.len()).map(|i| corner(line, i)[2]).collect();
    assert!(heights.iter().all(|z| *z == CORNER[2]), "{heights:?} {}", message(&s));
}

#[test]
fn a_new_drawing_clears_everything_in_one_step() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    draw_line(&mut s, &[at(2.0, 8.0, 0.0), at(14.0, 8.0, 0.0)]);
    assert!(ctrl(&mut s, "a"));
    assert_eq!(draw(&s)["selected"].as_array().unwrap().len(), 2);
    s.run("draw.clear", &Value::Null).unwrap();
    assert!(objects(&s).is_empty());
    assert_eq!(steps(&s).last().map(String::as_str), Some("New drawing"));
    ctrl(&mut s, "z");
    assert_eq!(objects(&s).len(), 2);
    assert!(widget(&panel(&s, "files"), "New drawing").is_some());
}

#[test]
fn a_frame_change_lets_go_of_what_it_hides() {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.resize(W, H);
    s.recording_open("drive", "KITTI object", vec![0.0, 0.1, 0.2], Vec::new(), false);
    for _ in 0..5 {
        s.update(W / H, H);
        for i in s.frames_wanted() {
            let pos = (0..400).map(|k| [f64::from(k % 20) * 0.5, f64::from(k / 20) * 0.5, 0.0]).collect();
            s.frame_ready(i as usize, alidian_core::octree::build(&mut alidian_core::io::MemSource::new(pos), &alidian_core::octree::BuildOpts::default(), &mut |_| {}).unwrap().tree);
        }
    }
    s.run("view.fit", &Value::Null).unwrap();
    s.update(W / H, H);
    draw_line(&mut s, &[[1.0, 1.0, 0.0], [8.0, 6.0, 0.0]]);
    key(&mut s, "l");
    click(&mut s, [2.0, 7.0, 0.0]);
    assert_eq!((draw(&s)["selected"].as_array().unwrap().len(), draw(&s)["draft"].as_u64()), (1, Some(1)));
    s.run("frame.next", &Value::Null).unwrap();
    s.update(W / H, H);
    assert!(draw(&s)["selected"].as_array().unwrap().is_empty());
    assert_eq!(draw(&s)["draft"], 0);
    key(&mut s, "Delete");
    assert_eq!(objects(&s).len(), 1, "the line of frame 0 is still there");
}

#[test]
fn grid_snap_lands_on_the_shown_grid() {
    // A yard whose corner is not on any whole number of metres.
    let points: Vec<[f64; 3]> = yard().into_iter().map(|p| [p[0] + 3.3, p[1] + 1.7, p[2]]).collect();
    let mut s = open_points(points);
    s.run("snap.set", &json!({ "kind": "grid", "on": true })).unwrap();
    s.run("snap.set", &json!({ "kind": "cloud", "on": false })).unwrap();
    // Far enough out that the grid is 10 m.
    s.camera.dist = 80.0;
    s.update(W / H, H);
    let spacing = f64::from(alidian_core::gizmo::grid_spacing(s.viewports()[0].camera.dist));
    assert_eq!(spacing, 10.0);
    let (x, y) = on_screen(&s, at(10.0, 10.0, 0.0));
    let snap = s.snap(0, x, y, None).unwrap();
    for (v, o) in [(snap.point.x, s.origin()[0]), (snap.point.y, s.origin()[1])] {
        let steps = (v - o) / spacing;
        assert!((steps - steps.round()).abs() < 1e-6, "{v} is not on a grid line {spacing} m apart from {o}");
    }
}

#[test]
fn a_positive_offset_grows_a_polygon_however_it_was_drawn() {
    for corners in [[(2.0, 2.0), (6.0, 2.0), (6.0, 6.0), (2.0, 6.0)], [(2.0, 2.0), (2.0, 6.0), (6.0, 6.0), (6.0, 2.0)]] {
        let mut s = open();
        key(&mut s, "o");
        for (x, y) in corners {
            click(&mut s, at(x, y, 0.0));
        }
        key(&mut s, "Enter");
        s.run("draw.offset", &json!({ "distance": 1.0 })).unwrap();
        assert!((objects(&s)[1]["area"].as_f64().unwrap() - 36.0).abs() < 1e-9, "{corners:?}");
    }
}

#[test]
fn a_key_pressed_mid_drag_keeps_the_move_undoable() {
    let mut s = open();
    draw_line(&mut s, &[at(2.0, 4.0, 0.0), at(14.0, 4.0, 0.0)]);
    key(&mut s, "v");
    let (from, to) = (on_screen(&s, at(14.0, 4.0, 0.0)), on_screen(&s, at(14.0, 9.0, 0.0)));
    pointer(&mut s, PointerKind::Down, from, 0);
    pointer(&mut s, PointerKind::Move, ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0), 0);
    pointer(&mut s, PointerKind::Move, to, 0);
    key(&mut s, "l");
    pointer(&mut s, PointerKind::Up, to, 0);
    assert_eq!(steps(&s).last().map(String::as_str), Some("Move corners"));
    ctrl(&mut s, "z");
    assert!(near(corner(&objects(&s)[0], 1), at(14.0, 4.0, 0.0), 1e-9));
    let _ = SHIFT;
}
