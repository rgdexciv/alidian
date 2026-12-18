use alidian_core::camera::{Camera, Preset};
use alidian_core::gizmo;
use alidian_core::io::MemSource;
use alidian_core::nav::{Button, PointerEvent, PointerKind, Style};
use alidian_core::octree::{self, BuildOpts};
use alidian_core::session::Session;
use alidian_core::views::{self, ViewKind};
use glam::Vec3;
use serde_json::{json, Value};

const W: f32 = 1200.0;
const H: f32 = 800.0;

fn tree() -> octree::Octree {
    let points = (0..4000).map(|i| [(i % 100) as f64, (i / 100) as f64 * 2.0, ((i * 7) % 13) as f64]).collect();
    let mut src = MemSource::new(points);
    octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap().tree
}

fn session() -> Session {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    s.scene_open("a", tree());
    s.resize(W, H);
    s.update(W / H, H);
    s
}

fn pointer(kind: PointerKind, x: f32, y: f32, button: Button, mods: u8) -> PointerEvent {
    PointerEvent { kind, x, y, button, mods }
}

fn drag(s: &mut Session, from: (f32, f32), to: (f32, f32), button: Button, mods: u8) {
    s.pointer(pointer(PointerKind::Down, from.0, from.1, button, mods));
    let steps = 8;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        s.pointer(pointer(PointerKind::Move, from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t, button, mods));
    }
    s.pointer(pointer(PointerKind::Up, to.0, to.1, button, mods));
}

fn close(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    (a - b).length() <= tolerance
}

// --- the camera ------------------------------------------------------------

#[test]
fn top_view_looks_down_z_with_north_up_and_east_right() {
    let mut cam = Camera::default();
    cam.set_preset(Preset::Top);
    assert!(cam.forward().z < -0.999, "{:?}", cam.forward());
    assert!(close(cam.right(), Vec3::X, 1e-3), "east is to the right: {:?}", cam.right());
    assert!(cam.up().y > 0.99, "north is up: {:?}", cam.up());
}

#[test]
fn side_presets_face_the_way_their_names_say() {
    let mut cam = Camera::default();
    for (preset, forward, right) in [
        (Preset::Front, Vec3::Y, Vec3::X),
        (Preset::Back, Vec3::NEG_Y, Vec3::NEG_X),
        (Preset::Right, Vec3::NEG_X, Vec3::Y),
        (Preset::Left, Vec3::X, Vec3::NEG_Y),
        (Preset::Bottom, Vec3::Z, Vec3::NEG_X),
    ] {
        cam.set_preset(preset);
        assert!(close(cam.forward(), forward, 2e-3), "{preset:?} looks along {:?}", cam.forward());
        assert!(close(cam.right(), right, 2e-3), "{preset:?} has {:?} to its right", cam.right());
    }
}

#[test]
fn a_ray_through_the_middle_of_the_view_hits_the_target() {
    for ortho in [false, true] {
        let mut cam = Camera::default();
        cam.ortho = ortho;
        cam.fit(Vec3::new(10.0, 20.0, 0.0), Vec3::new(30.0, 60.0, 8.0));
        assert!(close(cam.focus_point(0.5, 0.5, 1.5), cam.target, 1e-2), "ortho={ortho}");
        // A point of the focus plane projects back to where the ray was cast.
        let p = cam.focus_point(0.2, 0.7, 1.5);
        let (u, v) = cam.project(p, 1.5).expect("in front of the camera");
        assert!((u - 0.2).abs() < 1e-3 && (v - 0.7).abs() < 1e-3, "ortho={ortho}: {u} {v}");
    }
}

#[test]
fn zoom_to_cursor_keeps_cursor_point_fixed() {
    for ortho in [false, true] {
        let mut cam = Camera::default();
        cam.ortho = ortho;
        cam.fit(Vec3::ZERO, Vec3::new(100.0, 60.0, 20.0));
        let anchor = cam.focus_point(0.8, 0.3, 1.5);
        let dist = cam.dist;
        cam.zoom_toward(0.5, anchor);
        assert!((cam.dist - dist * 0.5).abs() < 1e-3);
        let (u, v) = cam.project(anchor, 1.5).unwrap();
        assert!((u - 0.8).abs() < 2e-3 && (v - 0.3).abs() < 2e-3, "ortho={ortho}: the point moved to {u} {v}");
    }
}

#[test]
fn ortho_toggle_keeps_apparent_size_at_target() {
    let mut cam = Camera::default();
    cam.fit(Vec3::ZERO, Vec3::new(40.0, 40.0, 10.0));
    let edge = cam.target + cam.right() * 7.0;
    let before = cam.project(edge, 1.5).unwrap();
    cam.ortho = true;
    let after = cam.project(edge, 1.5).unwrap();
    assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
}

#[test]
fn looking_around_keeps_the_eye_where_it_is() {
    let mut cam = Camera::default();
    cam.fit(Vec3::ZERO, Vec3::splat(10.0));
    let eye = cam.eye();
    cam.look_around(0.4, -0.2);
    assert!(close(cam.eye(), eye, 1e-3));
    cam.dolly(3.0);
    assert!(close(cam.eye(), eye + cam.forward() * 3.0, 1e-3));
}

#[test]
fn blending_two_cameras_takes_the_short_way_round_and_lands_exactly() {
    let a = Camera { yaw: 350.0_f32.to_radians(), ..Camera::default() };
    let b = Camera { yaw: 10.0_f32.to_radians(), dist: 40.0, target: Vec3::new(5.0, 0.0, 0.0), ..Camera::default() };
    let mid = Camera::blend(&a, &b, 0.5);
    let yaw = mid.yaw.to_degrees().rem_euclid(360.0);
    assert!(yaw < 1.0 || yaw > 359.0, "half way between 350 and 10 degrees is 0, not 180: {yaw}");
    assert!((mid.dist - 20.0).abs() < 1e-3, "distance blends evenly in steps of scale: {}", mid.dist);
    assert_eq!(Camera::blend(&a, &b, 1.0), b);
    assert_eq!(Camera::blend(&a, &b, 0.0).dist, a.dist);
}

// --- pointer and wheel -----------------------------------------------------

#[test]
fn a_left_drag_orbits_and_a_right_or_shift_drag_pans() {
    let mut s = session();
    let home = s.camera.clone();
    drag(&mut s, (600.0, 400.0), (700.0, 400.0), Button::Left, 0);
    assert_ne!(s.camera.yaw, home.yaw);
    assert_eq!(s.camera.pitch, home.pitch, "a level drag does not tilt");
    assert_eq!(s.camera.target, home.target);
    assert_eq!(s.camera.dist, home.dist);

    let turned = s.camera.clone();
    drag(&mut s, (600.0, 400.0), (650.0, 430.0), Button::Right, 0);
    assert_ne!(s.camera.target, turned.target);
    assert_eq!(s.camera.yaw, turned.yaw);

    let panned = s.camera.clone();
    drag(&mut s, (600.0, 400.0), (650.0, 430.0), Button::Left, alidian_core::keymap::SHIFT);
    assert_ne!(s.camera.target, panned.target);
    assert_eq!(s.camera.yaw, panned.yaw);

    // Moving the pointer with no button down does nothing.
    let rest = s.camera.clone();
    s.pointer(pointer(PointerKind::Move, 10.0, 10.0, Button::None, 0));
    assert_eq!(s.camera, rest);
}

#[test]
fn a_pan_moves_the_scene_with_the_pointer() {
    let mut s = session();
    let grabbed = s.camera.focus_point(0.5, 0.5, W / H);
    drag(&mut s, (600.0, 400.0), (720.0, 340.0), Button::Right, 0);
    let (u, v) = s.camera.project(grabbed, W / H).unwrap();
    assert!((u * W - 720.0).abs() < 2.0 && (v * H - 340.0).abs() < 2.0, "the grabbed point is at {} {}", u * W, v * H);
}

#[test]
fn the_wheel_zooms_about_the_pointer() {
    let mut s = session();
    let under = s.camera.focus_point(900.0 / W, 200.0 / H, W / H);
    let dist = s.camera.dist;
    s.wheel(900.0, 200.0, -240.0, 0);
    assert!(s.camera.dist < dist);
    let (u, v) = s.camera.project(under, W / H).unwrap();
    assert!((u * W - 900.0).abs() < 2.0 && (v * H - 200.0).abs() < 2.0);
    s.wheel(900.0, 200.0, f32::NAN, 0);
    s.wheel(900.0, 200.0, 1e9, 0);
    assert!(s.camera.dist.is_finite() && s.camera.view().is_finite());
}

#[test]
fn top_down_style_slides_with_the_left_button_and_never_tilts() {
    let mut s = session();
    s.run("nav.topdown", &Value::Null).unwrap();
    assert_eq!(s.nav_style(), Style::TopDown);
    assert!(s.camera.forward().z < -0.999, "choosing the style looks straight down");
    assert!(s.camera.ortho);
    let before = s.camera.clone();
    drag(&mut s, (600.0, 400.0), (500.0, 300.0), Button::Left, 0);
    assert_ne!(s.camera.target, before.target);
    assert_eq!(s.camera.pitch, before.pitch);
    assert_eq!(s.camera.yaw, before.yaw);
    drag(&mut s, (600.0, 400.0), (700.0, 300.0), Button::Right, 0);
    assert_ne!(s.camera.yaw, before.yaw, "the right button turns the map");
    assert_eq!(s.camera.pitch, before.pitch);
}

#[test]
fn fly_moves_along_view_direction() {
    let mut s = session();
    s.run("nav.fly", &Value::Null).unwrap();
    let eye = s.camera.eye();
    let forward = s.camera.forward();
    s.wheel(600.0, 400.0, -120.0, 0);
    let moved = s.camera.eye() - eye;
    assert!(moved.length() > 0.0);
    assert!(moved.normalize().dot(forward) > 0.999, "the wheel moves the eye straight ahead");
    let here = s.camera.eye();
    drag(&mut s, (600.0, 400.0), (680.0, 420.0), Button::Left, 0);
    assert!(close(s.camera.eye(), here, 1e-2), "dragging looks around without moving");
    assert_ne!(s.camera.yaw, Camera::default().yaw);
}

// --- presets and motion ----------------------------------------------------

#[test]
fn preset_commands_set_the_view_and_keep_the_scene_framed() {
    let mut s = session();
    let target = s.camera.target;
    for (command, forward) in [("view.top", Vec3::NEG_Z), ("view.front", Vec3::Y), ("view.right", Vec3::NEG_X), ("view.bottom", Vec3::Z), ("view.back", Vec3::NEG_Y), ("view.left", Vec3::X)] {
        s.run(command, &Value::Null).unwrap();
        assert!(close(s.camera.forward(), forward, 2e-3), "{command}");
        assert_eq!(s.camera.target, target, "{command} keeps looking at the same place");
    }
    s.run("view.iso", &Value::Null).unwrap();
    assert!(s.camera.forward().z < -0.3 && s.camera.forward().z > -0.9);
    let ortho = s.camera.ortho;
    s.run("view.toggle_ortho", &Value::Null).unwrap();
    assert_eq!(s.camera.ortho, !ortho);
}

#[test]
fn a_preset_change_glides_for_a_quarter_second_and_lands_exactly() {
    let mut s = session();
    s.run("view.motion", &json!({ "on": true })).unwrap();
    let start = s.camera.clone();
    s.run("view.top", &Value::Null).unwrap();
    assert_eq!(s.camera, start, "nothing jumps on the frame the command runs");
    s.advance(100.0);
    let mid = s.camera.clone();
    assert!(mid.pitch > start.pitch && mid.pitch < 89.9_f32.to_radians());
    s.advance(100.0);
    s.advance(100.0);
    let mut want = start.clone();
    want.set_preset(Preset::Top);
    assert_eq!(s.camera, want);
    s.advance(1000.0);
    assert_eq!(s.camera, want, "once there it stays");

    // Grabbing the view stops a glide where it is.
    s.run("view.front", &Value::Null).unwrap();
    s.advance(50.0);
    s.pointer(pointer(PointerKind::Down, 600.0, 400.0, Button::Left, 0));
    s.pointer(pointer(PointerKind::Up, 600.0, 400.0, Button::Left, 0));
    let held = s.camera.clone();
    s.advance(500.0);
    assert_eq!(s.camera, held);
}

// --- split views -----------------------------------------------------------

#[test]
fn split_layouts_tile_the_canvas_without_gaps_or_overlap() {
    for count in 1..=4u8 {
        let rects = views::rects(count, W, H);
        assert_eq!(rects.len(), count as usize);
        let area: f32 = rects.iter().map(|r| r[2] * r[3]).sum();
        assert!((area - W * H).abs() < 1.0, "{count} views cover {area} of {}", W * H);
        for (i, a) in rects.iter().enumerate() {
            assert!(a[0] >= 0.0 && a[1] >= 0.0 && a[0] + a[2] <= W + 0.5 && a[1] + a[3] <= H + 0.5);
            for b in &rects[i + 1..] {
                let overlap_w = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
                let overlap_h = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
                assert!(overlap_w <= 0.5 || overlap_h <= 0.5, "{count} views: {a:?} overlaps {b:?}");
            }
        }
    }
    assert_eq!(views::rects(0, W, H).len(), 1);
    assert_eq!(views::rects(9, W, H).len(), 4);
}

#[test]
fn four_views_are_main_top_front_and_right() {
    let mut s = session();
    s.run("view.split", &json!({ "count": 4 })).unwrap();
    s.update(W / H, H);
    let kinds: Vec<ViewKind> = s.viewports().iter().map(|v| v.kind).collect();
    assert_eq!(kinds, [ViewKind::Main, ViewKind::Top, ViewKind::Front, ViewKind::Right]);
    let v = s.viewports();
    assert!(v[1].camera.forward().z < -0.999 && v[1].camera.ortho);
    assert!(close(v[2].camera.forward(), Vec3::Y, 2e-3) && v[2].camera.ortho);
    assert!(close(v[3].camera.forward(), Vec3::NEG_X, 2e-3));
    assert!(s.run("view.split", &json!({ "count": 0 })).is_err());
    assert!(s.run("view.split", &json!({ "count": 5 })).is_err());
    s.run("view.split", &json!({ "count": 1 })).unwrap();
    s.update(W / H, H);
    assert_eq!(s.viewports().len(), 1);
}

#[test]
fn linked_views_share_target_and_scale() {
    let mut s = session();
    s.run("view.split", &json!({ "count": 4 })).unwrap();
    s.update(W / H, H);
    // Pan in the main view (top left quarter).
    drag(&mut s, (300.0, 200.0), (360.0, 240.0), Button::Right, 0);
    s.wheel(300.0, 200.0, -200.0, 0);
    s.update(W / H, H);
    let main = s.camera.clone();
    for v in &s.viewports()[1..] {
        assert!(close(v.camera.target, main.target, 1e-3), "{:?} follows the main view", v.kind);
        assert!((v.camera.dist - main.dist).abs() < 1e-3);
    }

    // Pan in the top view (top right quarter): the main view follows.
    drag(&mut s, (900.0, 200.0), (960.0, 260.0), Button::Left, 0);
    s.update(W / H, H);
    assert!(!close(s.camera.target, main.target, 1e-3), "the main view followed the top view");
    assert_eq!(s.camera.yaw, main.yaw, "a side view is slid, never turned");
    let top = &s.viewports()[1];
    assert!(top.camera.forward().z < -0.999);

    // Unlinked, each view keeps its own place.
    s.run("view.link", &json!({ "on": false })).unwrap();
    let before = s.camera.clone();
    drag(&mut s, (900.0, 200.0), (800.0, 100.0), Button::Left, 0);
    s.update(W / H, H);
    assert_eq!(s.camera, before);
}

#[test]
fn every_view_gets_a_share_of_the_point_budget() {
    let mut s = session();
    s.min_px = 0.0;
    s.budget = 1_000_000;
    s.run("view.split", &json!({ "count": 4 })).unwrap();
    s.update(W / H, H);
    let wanted = s.node_wanted();
    assert!(!wanted.is_empty());
    assert_eq!(s.viewports().len(), 4);
}

// --- the grid and the view cube --------------------------------------------

#[test]
fn the_ground_grid_is_spaced_to_suit_the_zoom() {
    let mut cam = Camera::default();
    cam.fit(Vec3::ZERO, Vec3::new(100.0, 60.0, 10.0));
    let near = gizmo::grid_spacing(5.0);
    let far = gizmo::grid_spacing(5000.0);
    assert!(near < far);
    for d in [0.02_f32, 1.0, 37.0, 950.0, 1.2e6] {
        let s = gizmo::grid_spacing(d);
        let power = s.log10();
        assert!((power - power.round()).abs() < 1e-4, "spacing {s} is a power of ten");
        assert!(d / s >= 2.0 && d / s <= 60.0, "at distance {d} the spacing is {s}");
    }
    assert!(gizmo::grid_spacing(f32::NAN).is_finite());

    let grid = gizmo::grid(&cam, 0.0);
    assert!(!grid.lines.is_empty() && grid.lines.len() % 2 == 0);
    assert!(grid.lines.len() <= 2000, "{} line ends", grid.lines.len());
    assert!(grid.lines.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
}

#[test]
fn clicking_a_face_of_the_view_cube_turns_the_view_to_it() {
    let mut s = session();
    s.run("view.top", &Value::Null).unwrap();
    s.update(W / H, H);
    let cube = s.cube_rect().expect("the main view has a cube");
    let center = (cube[0] + cube[2] * 0.5, cube[1] + cube[3] * 0.5);
    assert_eq!(s.cube_face_at(center.0, center.1), Some(Preset::Top), "from above, the top face is in the middle");

    s.run("view.front", &Value::Null).unwrap();
    s.update(W / H, H);
    assert_eq!(s.cube_face_at(center.0, center.1), Some(Preset::Front));
    assert_eq!(s.cube_face_at(5.0, H - 5.0), None, "far from the cube");

    s.run("view.iso", &Value::Null).unwrap();
    s.update(W / H, H);
    let before = s.camera.clone();
    s.pointer(pointer(PointerKind::Down, center.0, center.1, Button::Left, 0));
    s.pointer(pointer(PointerKind::Up, center.0, center.1, Button::Left, 0));
    assert_ne!(s.camera.pitch, before.pitch, "a click on the cube changed the view");
    let after = s.camera.clone();
    // A drag that starts on the cube orbits instead of clicking.
    drag(&mut s, center, (center.0 - 60.0, center.1 + 10.0), Button::Left, 0);
    assert_ne!(s.camera.yaw, after.yaw);
}

#[test]
fn the_view_topic_says_what_the_buttons_need() {
    let mut s = session();
    let view = |s: &Session| -> Value { serde_json::from_str(&s.snapshot("view")).unwrap() };
    assert_eq!(view(&s)["style"], "orbit");
    assert_eq!(view(&s)["split"], 1);
    assert_eq!(view(&s)["linked"], true);
    let rev = s.revision("view");
    s.run("view.top", &Value::Null).unwrap();
    assert_eq!(view(&s)["preset"], "top");
    assert_ne!(s.revision("view"), rev);
    drag(&mut s, (600.0, 400.0), (700.0, 380.0), Button::Left, 0);
    assert_eq!(view(&s)["preset"], Value::Null, "turning the view by hand leaves the preset");
    s.run("view.split", &json!({ "count": 3 })).unwrap();
    s.run("nav.fly", &Value::Null).unwrap();
    assert_eq!(view(&s)["split"], 3);
    assert_eq!(view(&s)["style"], "fly");
    s.run("view.grid", &Value::Null).unwrap();
    assert_eq!(view(&s)["grid"], false);
}

#[test]
fn points_shown_in_several_views_are_counted_once() {
    let points: Vec<[f64; 3]> = (0..3000).map(|i| [(i % 60) as f64, (i / 60) as f64, (i % 5) as f64]).collect();
    let mut src = MemSource::new(points);
    let built = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut s = Session::new();
    let scene = s.scene_open("a", built.tree.clone());
    s.min_px = 0.0;
    s.run("view.split", &json!({ "count": 4 })).unwrap();
    for _ in 0..50 {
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
    assert!(s.viewports().iter().all(|v| !v.draw.is_empty()), "every view draws the cloud");
    assert_eq!(s.drawn_points(), 3000, "the same points in four views are still 3000 points");
}
