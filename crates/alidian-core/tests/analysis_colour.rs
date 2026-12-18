//! Colour from an orthophoto: an image placed by its world file colours each
//! point by its place in plan; points outside the image keep their colour.

use alidian_core::analysis::colour::{colour_points, image_size, orthophoto, world_file, Ortho};
use alidian_core::cloud::Points;
use alidian_core::session::Session;
use serde_json::{json, Value};

#[test]
fn a_world_file_is_read() {
    let w = world_file("0.5\r\n0.0\n0.0\n  -0.5\n512000.25\n4649999.75\n").unwrap();
    assert_eq!(w, [0.5, 0.0, 0.0, -0.5, 512000.25, 4649999.75]);
    assert!(world_file("0.5\n0\n0\n-0.5\n512000").is_err(), "five numbers");
    assert!(world_file("0.5\n0\n0\nminus\n1\n2").is_err());
    assert!(world_file("0\n0\n0\n0\n1\n2").unwrap_err().contains("pixel"), "no size");
}

/// A 4 by 3 image, each pixel its own colour; the bottom right is clear.
fn image() -> Vec<u8> {
    let mut rgba = Vec::new();
    for row in 0..3u8 {
        for col in 0..4u8 {
            let clear = row == 2 && col == 3;
            rgba.extend([col * 60, row * 100, 7, if clear { 0 } else { 255 }]);
        }
    }
    rgba
}

/// The upper-left pixel's middle at (0.5, 2.5), pixels 1 m across.
const WORLD: [f64; 6] = [1.0, 0.0, 0.0, -1.0, 0.5, 2.5];

fn points(at: &[[f64; 2]]) -> Points {
    let mut p = Points::default();
    for (i, xy) in at.iter().enumerate() {
        p.pos.push([xy[0] as f32, xy[1] as f32, 0.0]);
        p.rgb.push([1, 2, 3]);
        p.index.push(i as u32);
    }
    p
}

#[test]
fn points_take_the_colour_under_them() {
    let rgba = image();
    let ortho = Ortho { width: 4, height: 3, rgba: &rgba, world: WORLD };
    // The origin is the scene's: points sit at origin + their place.
    let mut p = points(&[[0.5 - 100.0, 2.5 - 200.0], [2.9 - 100.0, 1.2 - 200.0], [3.6 - 100.0, 1.4 - 200.0]]);
    let done = colour_points(&mut p, [100.0, 200.0, 0.0], &ortho);
    assert_eq!(p.rgb[0], [0, 0, 7], "the upper-left pixel");
    assert_eq!(p.rgb[1], [120, 100, 7], "col 2, row 1");
    assert_eq!(p.rgb[2], [180, 100, 7], "col 3, row 1");
    assert_eq!(done.coloured, 3);
    assert_eq!(done.before, vec![(0, [1, 2, 3]), (1, [1, 2, 3]), (2, [1, 2, 3])]);
    // A turned image: its columns run south and its rows east.
    let turned = Ortho { width: 4, height: 3, rgba: &rgba, world: [0.0, -1.0, 1.0, 0.0, 0.5, 2.5] };
    let mut q = points(&[[1.5, 0.5]]);
    colour_points(&mut q, [0.0; 3], &turned);
    assert_eq!(q.rgb[0], [120, 100, 7], "col 2, row 1");
}

#[test]
fn points_outside_keep_theirs() {
    let rgba = image();
    let ortho = Ortho { width: 4, height: 3, rgba: &rgba, world: WORLD };
    // West of the image, north of it, and on its clear pixel.
    let mut p = points(&[[-0.6, 1.0], [1.0, 3.2], [3.5, 0.5]]);
    let done = colour_points(&mut p, [0.0; 3], &ortho);
    assert_eq!(p.rgb, vec![[1, 2, 3]; 3]);
    assert_eq!((done.coloured, done.outside), (0, 3));
    // A cloud without colours is given them, black where the image does not reach.
    let mut bare = points(&[[0.5, 2.5], [-5.0, -5.0]]);
    bare.rgb.clear();
    colour_points(&mut bare, [0.0; 3], &ortho);
    assert_eq!(bare.rgb, vec![[0, 0, 7], [0, 0, 0]]);
}

/// The first bytes of a PNG of the given size.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    b.extend(b"IHDR");
    b.extend(width.to_be_bytes());
    b.extend(height.to_be_bytes());
    b.extend([8, 6, 0, 0, 0]);
    b
}

#[test]
fn an_image_is_measured_from_its_first_bytes_and_a_huge_one_is_refused() {
    assert_eq!(image_size(&png(640, 480)).unwrap(), (640, 480));
    // A JPEG: start, an APP0 block, then the frame with its size.
    let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x01, 0xe0, 0x02, 0x80, 0x03];
    assert_eq!(image_size(&jpeg).unwrap(), (640, 480));
    assert!(image_size(&png(10_000, 7_000)).unwrap_err().contains("megapixels"));
    assert!(image_size(b"II*\0 a tiff").unwrap_err().contains("PNG or JPEG"));
}

#[test]
fn colouring_takes_an_image_and_its_world_file() {
    let mut s = Session::new();
    let built = alidian_core::octree::build(&mut alidian_core::io::MemSource::new(vec![[0.5, 0.5, 0.0]; 3]), &Default::default(), &mut |_| {}).unwrap();
    let scene = s.scene_open("site.las", built.tree);
    let world = "1\n0\n0\n-1\n0.5\n2.5\n";
    let no = s.run("analysis.colour", &json!({ "files": [{ "name": "ortho.jpg" }] })).unwrap_err();
    assert!(no.contains("world file"), "{no}");
    let tiff = s.run("analysis.colour", &json!({ "files": [{ "name": "ortho.tif" }, { "name": "ortho.tfw", "text": world }] })).unwrap_err();
    assert!(tiff.contains("TIFF"), "{tiff}");
    s.run("analysis.colour", &json!({ "files": [{ "name": "Ortho.JPG" }, { "name": "ortho.jgw", "text": world }] })).unwrap();
    let queued = s.take_analyses();
    assert_eq!(queued[0].1, scene);
    assert_eq!(s.analysis_image(queued[0].0).as_deref(), Some("Ortho.JPG"), "the page hands this image to the worker");
    let (w, image) = orthophoto(&[("ortho.png".into(), None), ("ortho.pgw".into(), Some(world.into()))]).unwrap();
    assert_eq!((w, image.as_str()), (WORLD, "ortho.png"));
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert_eq!(topic["running"][0]["title"], "Colour");
}

#[test]
fn a_change_to_the_points_is_undone_once() {
    let mut s = Session::new();
    let built = alidian_core::octree::build(&mut alidian_core::io::MemSource::new(vec![[0.5, 0.5, 0.0]; 3]), &Default::default(), &mut |_| {}).unwrap();
    s.scene_open("site.las", built.tree);
    s.run("analysis.colour", &json!({ "files": [{ "name": "o.png" }, { "name": "o.pgw", "text": "1 0 0 -1 0.5 2.5" }] })).unwrap();
    let job = s.take_analyses()[0].0;
    let outcome = json!({ "message": "Coloured 3 points.", "changed": [0], "updated": 3, "undo": 7, "colours_added": true });
    s.analysis_done(job, &outcome.to_string()).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("scene")).unwrap();
    assert_eq!(topic["scenes"][0]["attrs"]["rgb"], true, "the cloud has colours now");
    let result = 1;
    assert!(s.run("analysis.undo", &json!({ "result": 9 })).is_err());
    s.run("analysis.undo", &json!({ "result": result })).unwrap();
    let queued = s.take_analyses();
    assert_eq!(serde_json::from_str::<Value>(&queued[0].2).unwrap(), json!({ "kind": "undo", "id": 7 }));
    s.analysis_done(queued[0].0, &json!({ "message": "Put back the colours of 3 points.", "changed": [0] }).to_string()).unwrap();
    let topic: Value = serde_json::from_str(&s.snapshot("analysis")).unwrap();
    assert!(topic["results"][0]["undo"].is_null(), "undone once");
    assert!(s.run("analysis.undo", &json!({ "result": result })).unwrap_err().contains("nothing to undo"));
}
