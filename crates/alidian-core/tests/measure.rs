use alidian_core::io::MemSource;
use alidian_core::measure::{Kind, Measure, Units};
use alidian_core::nav::{Button, PointerEvent, PointerKind};
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::pick;
use alidian_core::session::Session;
use glam::Vec3;
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

/// A 21 x 21 grid of points one metre apart on the ground, and one point
/// four metres above the middle. The world origin is far from zero.
fn yard() -> (Vec<[f64; 3]>, [f64; 3]) {
    let corner = [512_000.0, 4_649_000.0, 100.0];
    let mut points = Vec::new();
    for y in 0..21 {
        for x in 0..21 {
            points.push([corner[0] + f64::from(x), corner[1] + f64::from(y), corner[2]]);
        }
    }
    points.push([corner[0] + 10.0, corner[1] + 10.0, corner[2] + 4.0]);
    (points, corner)
}

fn open() -> (Session, Built, [f64; 3]) {
    let (points, corner) = yard();
    let mut src = MemSource::new(points);
    let built = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    let scene = s.scene_open("yard", built.tree.clone());
    s.min_px = 0.0;
    s.resize(W, H);
    for _ in 0..100 {
        s.update(W / H, H);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    s.update(W / H, H);
    (s, built, corner)
}

/// Where a world point is on the canvas, in the main view.
fn on_screen(s: &Session, world: [f64; 3]) -> (f32, f32) {
    let o = s.origin();
    let local = Vec3::new((world[0] - o[0]) as f32, (world[1] - o[1]) as f32, (world[2] - o[2]) as f32);
    let (u, v) = s.camera.project(local, W / H).expect("in front of the camera");
    (u * W, v * H)
}

fn click(s: &mut Session, x: f32, y: f32) {
    s.pointer(PointerEvent { kind: PointerKind::Down, x, y, button: Button::Left, mods: 0 });
    s.pointer(PointerEvent { kind: PointerKind::Up, x, y, button: Button::Left, mods: 0 });
}

fn click_at(s: &mut Session, world: [f64; 3]) {
    let (x, y) = on_screen(s, world);
    click(s, x, y);
}

fn topic(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("measure")).unwrap()
}

fn m(kind: Kind, points: &[[f64; 3]]) -> Measure {
    Measure::new(1, kind, points.to_vec())
}

// --- the arithmetic --------------------------------------------------------

#[test]
fn distance_3_4_5() {
    let v = m(Kind::Distance, &[[0.0, 0.0, 0.0], [3.0, 0.0, 4.0]]).values();
    assert_eq!(v.length, Some(5.0));
    assert_eq!(v.horizontal, Some(3.0));
    assert_eq!(v.vertical, Some(4.0));
    let far = m(Kind::Distance, &[[512_000.0, 4_649_000.0, 100.0], [512_000.001, 4_649_000.0, 100.0]]).values();
    assert!((far.length.unwrap() - 0.001).abs() < 1e-9, "a millimetre is still a millimetre at survey coordinates");
}

#[test]
fn path_length_sums_segments() {
    let v = m(Kind::Path, &[[0.0, 0.0, 0.0], [3.0, 4.0, 0.0], [3.0, 4.0, 12.0], [3.0, 4.0, 12.0]]).values();
    assert_eq!(v.length, Some(17.0));
    assert_eq!(v.horizontal, Some(5.0));
    assert_eq!(m(Kind::Path, &[[1.0, 1.0, 1.0]]).values().length, Some(0.0));
}

#[test]
fn area_of_unit_square_is_one_at_any_tilt() {
    let flat = m(Kind::Area, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]]).values();
    assert!((flat.area.unwrap() - 1.0).abs() < 1e-12);
    assert!((flat.plan_area.unwrap() - 1.0).abs() < 1e-12);
    assert!((flat.length.unwrap() - 4.0).abs() < 1e-12, "the length of an area is its outline");
    // The same square stood up on one edge: full area, no ground area.
    let wall = m(Kind::Area, &[[5.0, 5.0, 0.0], [6.0, 5.0, 0.0], [6.0, 5.0, 1.0], [5.0, 5.0, 1.0]]).values();
    assert!((wall.area.unwrap() - 1.0).abs() < 1e-12);
    assert!(wall.plan_area.unwrap().abs() < 1e-12);
    // Tilted 45 degrees about the x axis.
    let r = std::f64::consts::FRAC_1_SQRT_2;
    let tilt = m(Kind::Area, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, r, r], [0.0, r, r]]).values();
    assert!((tilt.area.unwrap() - 1.0).abs() < 1e-12);
    assert!((tilt.plan_area.unwrap() - r).abs() < 1e-12);
    // Winding the other way gives the same area, and a line has none.
    let back = m(Kind::Area, &[[0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]]).values();
    assert!((back.area.unwrap() - 1.0).abs() < 1e-12);
    assert_eq!(m(Kind::Area, &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]).values().area, Some(0.0));
}

#[test]
fn angle_of_right_corner_is_90() {
    let v = m(Kind::Angle, &[[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 5.0, 0.0]]).values();
    assert!((v.angle_deg.unwrap() - 90.0).abs() < 1e-9);
    let straight = m(Kind::Angle, &[[-2.0, 0.0, 0.0], [0.0, 0.0, 0.0], [7.0, 0.0, 0.0]]).values();
    assert!((straight.angle_deg.unwrap() - 180.0).abs() < 1e-6);
    assert_eq!(m(Kind::Angle, &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]]).values().angle_deg, None, "no angle at a corner with no arm");
}

#[test]
fn slope_of_1_in_10_is_10_percent() {
    let v = m(Kind::Slope, &[[0.0, 0.0, 0.0], [6.0, 8.0, 1.0]]).values();
    assert!((v.slope_pct.unwrap() - 10.0).abs() < 1e-9);
    assert!((v.angle_deg.unwrap() - 5.710_593_137).abs() < 1e-6);
    let down = m(Kind::Slope, &[[6.0, 8.0, 1.0], [0.0, 0.0, 0.0]]).values();
    assert!((down.slope_pct.unwrap() + 10.0).abs() < 1e-9, "downhill is negative");
    assert_eq!(m(Kind::Slope, &[[0.0, 0.0, 0.0], [0.0, 0.0, 3.0]]).values().slope_pct, None, "straight up has no percentage");
}

#[test]
fn height_ignores_horizontal_offset() {
    let v = m(Kind::Height, &[[0.0, 0.0, 2.0], [50.0, -30.0, 6.5]]).values();
    assert_eq!(v.vertical, Some(4.5));
    assert_eq!(v.length, None);
}

#[test]
fn values_are_written_in_the_chosen_unit_and_decimals() {
    let metres = Units { feet: false, decimals: 2 };
    let feet = Units { feet: true, decimals: 1 };
    assert_eq!(metres.length(12.3456), "12.35 m");
    assert_eq!(feet.length(1.0), "3.3 ft");
    assert_eq!(metres.area(2.0), "2.00 m\u{b2}");
    assert_eq!(feet.area(1.0), "10.8 ft\u{b2}");
    assert_eq!(metres.angle(45.0), "45.00\u{b0}");
    assert_eq!(metres.percent(-10.0), "-10.00 %");
    assert_eq!(metres.length(f64::NAN), "\u{2013}");
}

// --- picking ---------------------------------------------------------------

#[test]
fn pick_returns_front_most_point() {
    let (mut s, _, corner) = open();
    s.run("view.top", &Value::Null).unwrap();
    s.update(W / H, H);
    let tip = [corner[0] + 10.0, corner[1] + 10.0, corner[2] + 4.0];
    let (x, y) = on_screen(&s, tip);
    let hit = pick::pick(&s, 0, x, y, 6.0).expect("something is under the pointer");
    // From above, the raised point hides the ground point under it.
    assert!((hit.world[2] - tip[2]).abs() < 1e-3, "picked height {}", hit.world[2]);
    assert!((hit.world[0] - tip[0]).abs() < 1e-3 && (hit.world[1] - tip[1]).abs() < 1e-3);
    assert_eq!(hit.index, 441, "the point's place in the file");

    let ground = [corner[0] + 3.0, corner[1] + 17.0, corner[2]];
    let (x, y) = on_screen(&s, ground);
    let hit = pick::pick(&s, 0, x + 2.0, y - 2.0, 6.0).unwrap();
    assert!((hit.world[0] - ground[0]).abs() < 1e-3 && (hit.world[1] - ground[1]).abs() < 1e-3, "a near miss snaps to the point");
    assert_eq!(hit.index, 17 * 21 + 3);
}

#[test]
fn pick_misses_where_there_is_nothing() {
    let (s, _, _) = open();
    assert!(pick::pick(&s, 0, 3.0, 3.0, 6.0).is_none(), "the corner of the view is empty space");
    assert!(pick::pick(&s, 9, 600.0, 400.0, 6.0).is_none(), "there is no view 9");
    assert!(pick::pick(&s, 0, f32::NAN, 400.0, 6.0).is_none());
    assert!(pick::pick(&Session::new(), 0, 10.0, 10.0, 6.0).is_none());
}

#[test]
fn pick_works_in_a_side_view_too() {
    let (mut s, _, corner) = open();
    s.run("view.split", &json!({ "count": 2 })).unwrap();
    s.update(W / H, H);
    // The second view looks straight down and fills the right half.
    let top = &s.viewports()[1];
    let o = s.origin();
    let target = [corner[0] + 5.0, corner[1] + 5.0, corner[2]];
    let local = Vec3::new((target[0] - o[0]) as f32, (target[1] - o[1]) as f32, (target[2] - o[2]) as f32);
    let (u, v) = top.camera.project(local, top.rect[2] / top.rect[3]).unwrap();
    let hit = pick::pick(&s, 1, top.rect[0] + u * top.rect[2], top.rect[1] + v * top.rect[3], 6.0).unwrap();
    assert_eq!(hit.index, 5 * 21 + 5);
}

// --- measuring by clicking -------------------------------------------------

#[test]
fn two_clicks_make_a_distance() {
    let (mut s, _, corner) = open();
    s.run("measure.distance", &Value::Null).unwrap();
    assert_eq!(topic(&s)["tool"], "measure.distance");
    let a = [corner[0] + 2.0, corner[1] + 2.0, corner[2]];
    let b = [corner[0] + 5.0, corner[1] + 6.0, corner[2]];
    click_at(&mut s, a);
    assert_eq!(topic(&s)["draft"]["points"], 1);
    assert_eq!(topic(&s)["items"].as_array().unwrap().len(), 0);
    click_at(&mut s, b);
    let t = topic(&s);
    assert_eq!(t["items"].as_array().unwrap().len(), 1);
    assert_eq!(t["items"][0]["kind"], "distance");
    assert_eq!(t["items"][0]["values"][0], json!({ "label": "Length", "text": "5.000 m" }));
    assert_eq!(t["draft"], Value::Null, "ready for the next one");
    assert_eq!(t["tool"], "measure.distance", "the tool stays in hand");
    assert_eq!(s.measures().len(), 1);
    let saved = &s.measures()[0];
    assert!((saved.points[0][0] - a[0]).abs() < 1e-3 && (saved.points[1][1] - b[1]).abs() < 1e-3, "stored in world coordinates");
}

#[test]
fn a_click_on_empty_space_adds_nothing_and_says_so() {
    let (mut s, _, _) = open();
    s.run("measure.distance", &Value::Null).unwrap();
    click(&mut s, 4.0, 4.0);
    assert_eq!(topic(&s)["draft"], Value::Null);
    let status: Value = serde_json::from_str(&s.snapshot("status")).unwrap();
    assert!(status["message"].as_str().unwrap().contains("No point"), "{status}");
}

#[test]
fn a_drag_turns_the_view_and_adds_no_point() {
    let (mut s, _, corner) = open();
    s.run("measure.path", &Value::Null).unwrap();
    let (x, y) = on_screen(&s, [corner[0] + 10.0, corner[1] + 10.0, corner[2]]);
    let yaw = s.camera.yaw;
    s.pointer(PointerEvent { kind: PointerKind::Down, x, y, button: Button::Left, mods: 0 });
    s.pointer(PointerEvent { kind: PointerKind::Move, x: x + 80.0, y, button: Button::Left, mods: 0 });
    s.pointer(PointerEvent { kind: PointerKind::Up, x: x + 80.0, y, button: Button::Left, mods: 0 });
    assert_ne!(s.camera.yaw, yaw);
    assert_eq!(topic(&s)["draft"], Value::Null);
}

#[test]
fn a_path_grows_until_enter_and_backspace_takes_a_point_back() {
    let (mut s, _, corner) = open();
    s.run("measure.path", &Value::Null).unwrap();
    for (dx, dy) in [(1.0, 1.0), (4.0, 1.0), (4.0, 5.0), (9.0, 9.0)] {
        click_at(&mut s, [corner[0] + dx, corner[1] + dy, corner[2]]);
    }
    assert_eq!(topic(&s)["draft"]["points"], 4);
    assert!(s.key("Backspace", "Backspace", 0, false));
    assert_eq!(topic(&s)["draft"]["points"], 3);
    assert!(s.key("Enter", "Enter", 0, false));
    let t = topic(&s);
    assert_eq!(t["items"][0]["kind"], "path");
    assert_eq!(t["items"][0]["values"][0]["text"], "7.000 m");
    assert_eq!(t["draft"], Value::Null);

    // Escape drops a draft first, then puts the tool down.
    click_at(&mut s, [corner[0] + 1.0, corner[1] + 1.0, corner[2]]);
    assert!(s.key("Escape", "Escape", 0, false));
    assert_eq!(topic(&s)["draft"], Value::Null);
    assert_eq!(topic(&s)["tool"], "measure.path");
    assert!(s.key("Escape", "Escape", 0, false));
    assert_eq!(topic(&s)["tool"], "select");
    assert_eq!(s.measures().len(), 1);
}

#[test]
fn an_area_needs_three_corners() {
    let (mut s, _, corner) = open();
    s.run("measure.area", &Value::Null).unwrap();
    click_at(&mut s, [corner[0] + 2.0, corner[1] + 2.0, corner[2]]);
    click_at(&mut s, [corner[0] + 6.0, corner[1] + 2.0, corner[2]]);
    assert!(s.run("measure.finish", &Value::Null).is_err());
    assert_eq!(s.measures().len(), 0);
    click_at(&mut s, [corner[0] + 6.0, corner[1] + 5.0, corner[2]]);
    click_at(&mut s, [corner[0] + 2.0, corner[1] + 5.0, corner[2]]);
    s.run("measure.finish", &Value::Null).unwrap();
    let item = &topic(&s)["items"][0];
    assert_eq!(item["values"][0], json!({ "label": "Area", "text": "12.00 m\u{b2}" }));
    assert!(item["values"].as_array().unwrap().iter().any(|v| v["label"] == "Outline" && v["text"] == "14.000 m"));
}

#[test]
fn angle_height_slope_and_point_take_their_fixed_number_of_clicks() {
    let (mut s, _, corner) = open();
    let p = |dx: f64, dy: f64, dz: f64| [corner[0] + dx, corner[1] + dy, corner[2] + dz];
    s.run("measure.angle", &Value::Null).unwrap();
    click_at(&mut s, p(5.0, 2.0, 0.0));
    click_at(&mut s, p(2.0, 2.0, 0.0));
    click_at(&mut s, p(2.0, 8.0, 0.0));
    s.run("measure.height", &Value::Null).unwrap();
    click_at(&mut s, p(3.0, 3.0, 0.0));
    click_at(&mut s, p(10.0, 10.0, 4.0));
    s.run("measure.point", &Value::Null).unwrap();
    click_at(&mut s, p(10.0, 10.0, 4.0));
    let t = topic(&s);
    let items = t["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["values"][0], json!({ "label": "Angle", "text": "90.00\u{b0}" }));
    assert_eq!(items[1]["values"][0], json!({ "label": "Height", "text": "4.000 m" }));
    assert_eq!(items[2]["kind"], "point");
    assert_eq!(items[2]["values"], json!([{ "label": "X", "text": "512010.000" }, { "label": "Y", "text": "4649010.000" }, { "label": "Z", "text": "104.000" }]));
}

#[test]
fn measures_can_be_renamed_deleted_and_cleared_and_units_changed() {
    let (mut s, _, corner) = open();
    s.run("measure.distance", &Value::Null).unwrap();
    for k in 0..3 {
        click_at(&mut s, [corner[0] + 1.0, corner[1] + 1.0 + f64::from(k), corner[2]]);
        click_at(&mut s, [corner[0] + 4.0, corner[1] + 1.0 + f64::from(k), corner[2]]);
    }
    let ids: Vec<u64> = s.measures().iter().map(|m| m.id).collect();
    assert_eq!(ids.len(), 3);
    assert!(ids[0] != ids[1] && ids[1] != ids[2]);
    assert_eq!(topic(&s)["items"][0]["name"], "Distance 1");
    s.run("measure.rename", &json!({ "id": ids[0], "name": "  Kerb to wall " })).unwrap();
    assert_eq!(topic(&s)["items"][0]["name"], "Kerb to wall");
    assert!(s.run("measure.rename", &json!({ "id": 999_999, "name": "x" })).is_err());

    s.run("units.set", &json!({ "feet": true, "decimals": 1 })).unwrap();
    assert_eq!(topic(&s)["items"][0]["values"][0]["text"], "9.8 ft");
    assert!(s.run("units.set", &json!({ "decimals": 99 })).is_ok());
    assert_eq!(topic(&s)["units"]["decimals"], 6, "decimals stop at six");

    s.run("measure.delete", &json!({ "id": ids[1] })).unwrap();
    assert_eq!(s.measures().len(), 2);
    s.run("measure.clear", &Value::Null).unwrap();
    assert_eq!(s.measures().len(), 0);
    assert_eq!(topic(&s)["items"].as_array().unwrap().len(), 0);
}

#[test]
fn measures_are_drawn_and_labelled_in_every_view() {
    let (mut s, _, corner) = open();
    s.run("measure.distance", &Value::Null).unwrap();
    click_at(&mut s, [corner[0] + 2.0, corner[1] + 2.0, corner[2]]);
    click_at(&mut s, [corner[0] + 5.0, corner[1] + 6.0, corner[2]]);
    s.update(W / H, H);
    let overlay = s.measure_overlay(0);
    assert!(!overlay.tris.is_empty(), "the line and its ends are drawn");
    assert!(overlay.tris.iter().chain(&overlay.lines).all(|v| v.pos.iter().all(|c| c.is_finite())));

    let labels = s.labels();
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].text, "5.000 m");
    let (ax, ay) = on_screen(&s, [corner[0] + 2.0, corner[1] + 2.0, corner[2]]);
    let (bx, by) = on_screen(&s, [corner[0] + 5.0, corner[1] + 6.0, corner[2]]);
    assert!((labels[0].x - (ax + bx) * 0.5).abs() < 2.0 && (labels[0].y - (ay + by) * 0.5).abs() < 2.0, "the label sits at the middle of the line");
    assert!(labels[0].visible);

    s.run("view.split", &json!({ "count": 2 })).unwrap();
    s.update(W / H, H);
    assert!(!s.measure_overlay(1).tris.is_empty());
    assert_eq!(s.labels().len(), 2, "one label in each view");
}

// --- steering by what is under the pointer ---------------------------------

#[test]
fn turning_pivots_on_the_point_that_was_grabbed() {
    let (mut s, _, corner) = open();
    let grabbed = [corner[0] + 18.0, corner[1] + 3.0, corner[2]];
    let (x, y) = on_screen(&s, grabbed);
    s.pointer(PointerEvent { kind: PointerKind::Down, x, y, button: Button::Left, mods: 0 });
    for step in 1..=6 {
        s.pointer(PointerEvent { kind: PointerKind::Move, x: x + 25.0 * step as f32, y: y + 6.0 * step as f32, button: Button::Left, mods: 0 });
    }
    s.pointer(PointerEvent { kind: PointerKind::Up, x: x + 150.0, y: y + 36.0, button: Button::Left, mods: 0 });
    let (nx, ny) = on_screen(&s, grabbed);
    assert!((nx - x).abs() < 1.5 && (ny - y).abs() < 1.5, "the grabbed point stayed under where it was grabbed: {nx} {ny} vs {x} {y}");
}

#[test]
fn the_wheel_zooms_on_the_point_under_the_pointer() {
    let (mut s, _, corner) = open();
    let under = [corner[0] + 10.0, corner[1] + 10.0, corner[2] + 4.0];
    let (x, y) = on_screen(&s, under);
    s.wheel(x, y, -400.0, 0);
    let (nx, ny) = on_screen(&s, under);
    assert!((nx - x).abs() < 1.5 && (ny - y).abs() < 1.5, "the raised point stayed put: {nx} {ny} vs {x} {y}");
}
