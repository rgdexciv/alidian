use alidian_core::clip::{self, Clip, Keep, Shape};
use alidian_core::io::MemSource;
use alidian_core::nav::{Button, PointerEvent, PointerKind};
use alidian_core::octree::{self, BuildOpts};
use alidian_core::pick;
use alidian_core::session::Session;
use glam::Vec3;
use serde_json::{json, Value};

fn clip(shape: Shape, keep: Keep) -> Clip {
    Clip { id: 1, name: String::new(), shape, keep, on: true }
}

fn unit_box() -> Shape {
    Shape::Box { center: [10.0, 20.0, 5.0], half: [2.0, 1.0, 0.5], yaw: 0.0 }
}

// --- the shapes ------------------------------------------------------------

#[test]
fn box_inside_and_outside() {
    let inside = [clip(unit_box(), Keep::Inside)];
    assert!(clip::contains(&inside, [10.0, 20.0, 5.0]));
    assert!(clip::contains(&inside, [12.0, 21.0, 5.5]), "the faces belong to the box");
    assert!(!clip::contains(&inside, [12.01, 20.0, 5.0]));
    assert!(!clip::contains(&inside, [10.0, 20.0, 5.6]));
    let outside = [clip(unit_box(), Keep::Outside)];
    assert!(!clip::contains(&outside, [10.0, 20.0, 5.0]));
    assert!(clip::contains(&outside, [12.01, 20.0, 5.0]));
}

#[test]
fn rotated_box() {
    let quarter = std::f64::consts::FRAC_PI_2;
    let turned = [clip(Shape::Box { center: [0.0, 0.0, 0.0], half: [4.0, 1.0, 1.0], yaw: quarter }, Keep::Inside)];
    assert!(clip::contains(&turned, [0.0, 3.5, 0.0]), "its long side now runs along y");
    assert!(!clip::contains(&turned, [3.5, 0.0, 0.0]));
    let eighth = [clip(Shape::Box { center: [0.0, 0.0, 0.0], half: [4.0, 0.5, 1.0], yaw: quarter / 2.0 }, Keep::Inside)];
    assert!(clip::contains(&eighth, [2.5, 2.5, 0.0]));
    assert!(!clip::contains(&eighth, [2.5, -2.5, 0.0]));
}

#[test]
fn slab_thickness() {
    let slab = [clip(Shape::Slab { point: [100.0, 0.0, 0.0], normal: [2.0, 0.0, 0.0], thickness: 1.0 }, Keep::Inside)];
    assert!(clip::contains(&slab, [100.0, 55.0, -9.0]));
    assert!(clip::contains(&slab, [100.5, 0.0, 0.0]), "half the thickness each side, however long the normal");
    assert!(clip::contains(&slab, [99.5, 0.0, 0.0]));
    assert!(!clip::contains(&slab, [100.51, 0.0, 0.0]));
    let broken = [clip(Shape::Slab { point: [0.0; 3], normal: [0.0; 3], thickness: 1.0 }, Keep::Inside)];
    assert!(clip::contains(&broken, [5.0, 5.0, 5.0]), "a slab with no direction clips nothing");
}

#[test]
fn concave_polygon() {
    // An L: the notch at the top right is outside.
    let ring = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 2.0], [2.0, 2.0], [2.0, 4.0], [0.0, 4.0]];
    let l = [clip(Shape::Polygon { ring: ring.clone(), z: None }, Keep::Inside)];
    assert!(clip::contains(&l, [1.0, 1.0, 99.0]));
    assert!(clip::contains(&l, [3.0, 1.0, -99.0]));
    assert!(clip::contains(&l, [1.0, 3.0, 0.0]));
    assert!(!clip::contains(&l, [3.0, 3.0, 0.0]), "inside the notch");
    assert!(!clip::contains(&l, [-0.1, 1.0, 0.0]));
    let banded = [clip(Shape::Polygon { ring, z: Some((0.0, 10.0)) }, Keep::Inside)];
    assert!(clip::contains(&banded, [1.0, 1.0, 5.0]));
    assert!(!clip::contains(&banded, [1.0, 1.0, 11.0]));
    let line = [clip(Shape::Polygon { ring: vec![[0.0, 0.0], [1.0, 1.0]], z: None }, Keep::Inside)];
    assert!(clip::contains(&line, [0.5, 0.5, 0.0]), "a polygon with fewer than three corners clips nothing");
}

#[test]
fn height_range() {
    let band = [clip(Shape::Height { min: 2.0, max: 5.0 }, Keep::Inside)];
    assert!(clip::contains(&band, [0.0, 0.0, 2.0]) && clip::contains(&band, [9.0, 9.0, 5.0]));
    assert!(!clip::contains(&band, [0.0, 0.0, 1.99]));
    let swapped = [clip(Shape::Height { min: 5.0, max: 2.0 }, Keep::Inside)];
    assert!(clip::contains(&swapped, [0.0, 0.0, 3.0]), "the two ends may be given either way round");
}

#[test]
fn stacked_clips_intersect() {
    let both = [clip(unit_box(), Keep::Inside), clip(Shape::Height { min: 5.2, max: 9.0 }, Keep::Inside)];
    assert!(clip::contains(&both, [10.0, 20.0, 5.3]));
    assert!(!clip::contains(&both, [10.0, 20.0, 5.0]), "in the box but under the height range");
    assert!(!clip::contains(&both, [50.0, 20.0, 5.3]), "in the height range but out of the box");
    assert!(clip::contains(&[], [1.0, 2.0, 3.0]), "with no clips everything shows");
}

#[test]
fn disabled_clip_is_ignored() {
    let mut off = clip(unit_box(), Keep::Inside);
    off.on = false;
    assert!(clip::contains(&[off], [999.0, 999.0, 999.0]));
}

#[test]
fn what_the_gpu_takes_and_what_is_left_for_the_cpu() {
    let mut clips: Vec<Clip> = (0..5).map(|i| Clip { id: i, name: String::new(), shape: unit_box(), keep: Keep::Inside, on: true }).collect();
    clips.push(clip(Shape::Height { min: 0.0, max: 1.0 }, Keep::Outside));
    clips.push(clip(Shape::Polygon { ring: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], z: None }, Keep::Inside));
    clips.push(Clip { on: false, ..clip(Shape::Slab { point: [0.0; 3], normal: [1.0, 0.0, 0.0], thickness: 1.0 }, Keep::Inside) });
    let gpu = clip::for_gpu(&clips, [0.0; 3], Vec3::new(10.0, 20.0, 0.0));
    assert_eq!(gpu.boxes.len(), 4, "four boxes fit on the GPU");
    assert_eq!(gpu.boxes[0].center, [0.0, 0.0, 5.0], "positions are given relative to the eye");
    assert_eq!(gpu.slabs.len(), 0, "a clip that is off is left out");
    assert_eq!(gpu.height, Some(([0.0, 1.0], false)));
    let cpu = clip::for_cpu(&clips);
    assert_eq!(cpu.len(), 2, "the fifth box and the polygon are done on the CPU");
}

// --- in a session ----------------------------------------------------------

fn session() -> (Session, [f64; 3]) {
    let corner = [512_000.0, 4_649_000.0, 100.0];
    let mut points = Vec::new();
    for y in 0..21 {
        for x in 0..21 {
            points.push([corner[0] + f64::from(x), corner[1] + f64::from(y), corner[2] + f64::from(x) * 0.1]);
        }
    }
    let mut src = MemSource::new(points);
    let built = octree::build(&mut src, &BuildOpts::default(), &mut |_| {}).unwrap();
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    let scene = s.scene_open("yard", built.tree.clone());
    s.min_px = 0.0;
    s.resize(1200.0, 800.0);
    for _ in 0..100 {
        s.update(1.5, 800.0);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, built.chunks[node as usize].clone());
        }
    }
    s.run("view.top", &Value::Null).unwrap();
    s.update(1.5, 800.0);
    (s, corner)
}

fn topic(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("clip")).unwrap()
}

#[test]
fn clip_commands_make_sensible_clips_from_the_scene() {
    let (mut s, corner) = session();
    for command in ["clip.box", "clip.slab", "clip.height"] {
        s.run(command, &Value::Null).unwrap();
    }
    let t = topic(&s);
    let items = t["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0]["kind"], "box");
    assert_eq!(items[0]["name"], "Box 1");
    assert_eq!(items[0]["keep"], "inside");
    assert_eq!(items[0]["on"], true);
    let centre = items[0]["center"].as_array().unwrap();
    assert!((centre[0].as_f64().unwrap() - (corner[0] + 10.0)).abs() < 0.5, "a new box sits in the middle of the cloud, in world coordinates");
    assert!(items[0]["half"][0].as_f64().unwrap() > 1.0);
    assert_eq!(items[1]["kind"], "slab");
    assert!(items[1]["thickness"].as_f64().unwrap() > 0.0);
    assert_eq!(items[2]["kind"], "height");
    assert!(items[2]["min"].as_f64().unwrap() >= corner[2] && items[2]["max"].as_f64().unwrap() <= corner[2] + 2.0);
    assert_eq!(s.clips().len(), 3);
}

#[test]
fn clips_can_be_edited_switched_inverted_and_deleted() {
    let (mut s, corner) = session();
    s.run("clip.box", &json!({ "center": [corner[0] + 5.0, corner[1] + 5.0, corner[2]], "half": [2.0, 2.0, 50.0] })).unwrap();
    let id = s.clips()[0].id;
    let rev = s.revision("clip");
    assert!(s.clip_shows([corner[0] + 5.0, corner[1] + 5.0, corner[2]]));
    assert!(!s.clip_shows([corner[0] + 15.0, corner[1] + 5.0, corner[2]]));

    s.run("clip.invert", &json!({ "id": id })).unwrap();
    assert_ne!(s.revision("clip"), rev);
    assert!(!s.clip_shows([corner[0] + 5.0, corner[1] + 5.0, corner[2]]));
    assert_eq!(topic(&s)["items"][0]["keep"], "outside");

    s.run("clip.toggle", &json!({ "id": id })).unwrap();
    assert!(s.clip_shows([corner[0] + 5.0, corner[1] + 5.0, corner[2]]), "switched off");
    s.run("clip.toggle", &json!({ "id": id })).unwrap();

    s.run("clip.update", &json!({ "id": id, "half": [1.0, 1.0, 50.0], "yaw": 45.0, "keep": "inside", "name": " North bay " })).unwrap();
    let item = &topic(&s)["items"][0];
    assert_eq!(item["name"], "North bay");
    assert_eq!(item["yaw"], 45.0, "angles are given and shown in degrees");
    assert_eq!(item["half"], json!([1.0, 1.0, 50.0]));

    assert!(s.run("clip.update", &json!({ "id": id, "half": [0.0, 1.0, 1.0] })).is_err(), "a box needs some size");
    assert!(s.run("clip.update", &json!({ "id": id, "half": [1.0, f64::NAN, 1.0] })).is_err());
    assert!(s.run("clip.update", &json!({ "id": 999, "yaw": 1.0 })).is_err());
    assert!(s.run("clip.update", &json!({ "id": id, "keep": "sideways" })).is_err());
    assert_eq!(topic(&s)["items"][0]["half"], json!([1.0, 1.0, 50.0]), "a refused edit changes nothing");

    s.run("clip.delete", &json!({ "id": id })).unwrap();
    assert!(s.clips().is_empty());
    s.run("clip.box", &Value::Null).unwrap();
    s.run("clip.height", &json!({ "min": 0.0, "max": 1.0 })).unwrap();
    s.run("clip.clear", &Value::Null).unwrap();
    assert!(s.clips().is_empty());
}

#[test]
fn an_area_measurement_becomes_a_polygon_clip() {
    let (mut s, corner) = session();
    let o = s.origin();
    let click = |s: &mut Session, dx: f64, dy: f64| {
        let local = Vec3::new((corner[0] + dx - o[0]) as f32, (corner[1] + dy - o[1]) as f32, (corner[2] + dx * 0.1 - o[2]) as f32);
        let (u, v) = s.camera.project(local, 1.5).unwrap();
        for kind in [PointerKind::Down, PointerKind::Up] {
            s.pointer(PointerEvent { kind, x: u * 1200.0, y: v * 800.0, button: Button::Left, mods: 0 });
        }
    };
    s.run("measure.area", &Value::Null).unwrap();
    for (dx, dy) in [(2.0, 2.0), (8.0, 2.0), (8.0, 8.0), (2.0, 8.0)] {
        click(&mut s, dx, dy);
    }
    s.run("measure.finish", &Value::Null).unwrap();
    let area = s.measures()[0].id;
    s.run("clip.from_area", &json!({ "id": area })).unwrap();
    assert_eq!(topic(&s)["items"][0]["kind"], "polygon");
    assert_eq!(topic(&s)["items"][0]["corners"], 4);
    assert!(s.clip_shows([corner[0] + 5.0, corner[1] + 5.0, corner[2]]));
    assert!(!s.clip_shows([corner[0] + 12.0, corner[1] + 5.0, corner[2]]));
    assert!(s.run("clip.from_area", &json!({ "id": 424242 })).is_err());
    assert!(s.needs_cpu_clip(), "a polygon is applied when points are handed to the GPU");
}

#[test]
fn a_clipped_point_cannot_be_picked() {
    let (mut s, corner) = session();
    let o = s.origin();
    let target = [corner[0] + 15.0, corner[1] + 10.0, corner[2] + 1.5];
    let local = Vec3::new((target[0] - o[0]) as f32, (target[1] - o[1]) as f32, (target[2] - o[2]) as f32);
    let (u, v) = s.camera.project(local, 1.5).unwrap();
    assert!(pick::pick(&s, 0, u * 1200.0, v * 800.0, 6.0).is_some());
    s.run("clip.box", &json!({ "center": [corner[0] + 5.0, corner[1] + 10.0, corner[2]], "half": [3.0, 3.0, 50.0] })).unwrap();
    assert!(pick::pick(&s, 0, u * 1200.0, v * 800.0, 6.0).is_none(), "the point is hidden by the clip");
}

#[test]
fn clips_are_outlined_in_the_view() {
    let (mut s, _) = session();
    assert!(s.clip_overlay(0).lines.is_empty());
    s.run("clip.box", &Value::Null).unwrap();
    s.run("clip.slab", &Value::Null).unwrap();
    let overlay = s.clip_overlay(0);
    assert!(overlay.lines.len() >= 24 + 8, "twelve edges for the box and four for the slab");
    assert!(overlay.lines.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
}
