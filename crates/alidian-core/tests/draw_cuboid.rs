//! Boxes drawn with three clicks, fitted to the points inside, and changed
//! by numbers.

mod draw_common;
use draw_common::*;
use serde_json::{json, Value};

/// The box's middle, size and heading in degrees.
fn cuboid(o: &Value) -> ([f64; 3], [f64; 3], f64) {
    let s = &o["shape"];
    let v = |k: &str| [0, 1, 2].map(|i| s[k][i].as_f64().unwrap());
    (v("center"), v("size"), s["yaw"].as_f64().unwrap().to_degrees())
}

fn draw_box(s: &mut alidian_core::session::Session, corners: [[f64; 3]; 3]) {
    key(s, "b");
    for p in corners {
        click(s, p);
    }
}

#[test]
fn three_clicks_make_a_box_with_the_heading_of_its_first_side() {
    let mut s = open();
    draw_box(&mut s, [at(4.0, 4.0, 0.0), at(12.0, 4.0, 0.0), at(12.0, 7.0, 0.0)]);
    let all = objects(&s);
    assert_eq!(all.len(), 1, "{}", message(&s));
    assert_eq!(all[0]["kind"], "box");
    let (middle, size, heading) = cuboid(&all[0]);
    assert!((size[0] - 8.0).abs() < 1e-6 && (size[1] - 3.0).abs() < 1e-6, "{size:?}");
    assert!(heading.abs() < 1e-6);
    assert!(near([middle[0], middle[1], 0.0], [CORNER[0] + 8.0, CORNER[1] + 5.5, 0.0], 1e-6));
    assert_eq!(steps(&s), ["Draw box"]);

    // A first side running north-east gives a heading of 45 degrees.
    let mut s = open();
    draw_box(&mut s, [at(4.0, 4.0, 0.0), at(10.0, 10.0, 0.0), at(8.0, 12.0, 0.0)]);
    let (_, _, heading) = cuboid(&objects(&s)[0]);
    assert!((heading - 45.0).abs() < 1e-6, "{heading}");
}

#[test]
fn the_height_fits_the_points_inside() {
    // A crate of points 1.5 m high standing on the yard.
    let mut points = yard();
    for z in 1..=5 {
        for x in 0..5 {
            for y in 0..3 {
                points.push(at(13.0 + f64::from(x) * 0.5, 13.0 + f64::from(y) * 0.5, f64::from(z) * 0.3));
            }
        }
    }
    let mut s = open_points(points);
    draw_box(&mut s, [at(12.0, 12.0, 0.0), at(16.0, 12.0, 0.0), at(16.0, 15.0, 0.0)]);
    let (middle, size, _) = cuboid(&objects(&s)[0]);
    assert!((size[2] - 1.5).abs() < 1e-6, "{size:?}");
    assert!((middle[2] - size[2] / 2.0 - CORNER[2]).abs() < 1e-6, "the box stands on the ground");

    // Over bare ground the box is the least height, standing on it.
    let mut s = open();
    draw_box(&mut s, [at(12.0, 12.0, 0.0), at(16.0, 12.0, 0.0), at(16.0, 15.0, 0.0)]);
    let (middle, size, _) = cuboid(&objects(&s)[0]);
    assert!((size[2] - 0.2).abs() < 1e-6, "{size:?}");
    assert!((middle[2] - 0.1 - CORNER[2]).abs() < 1e-6);
}

#[test]
fn a_box_with_no_width_is_refused() {
    let mut s = open();
    draw_box(&mut s, [at(4.0, 4.0, 0.0), at(12.0, 4.0, 0.0), at(15.0, 4.0, 0.0)]);
    assert!(objects(&s).is_empty());
    assert!(message(&s).contains("width"), "{}", message(&s));
    // The tool starts again for the next box.
    assert_eq!((draw(&s)["draft"].as_u64(), draw(&s)["tool"].as_str()), (Some(0), Some("Box")));
}

#[test]
fn fields_change_a_box_in_one_named_step() {
    let mut s = open();
    draw_box(&mut s, [at(4.0, 4.0, 0.0), at(12.0, 4.0, 0.0), at(12.0, 7.0, 0.0)]);
    let (_, before, _) = cuboid(&objects(&s)[0]);
    let width = widget(&panel(&s, "draw"), "Width (m)").expect("a width field");
    assert_eq!(width["value"], 3.0);
    press(&mut s, &width, Some(json!(4.5))).unwrap();
    let heading = widget(&panel(&s, "draw"), "Heading (degrees)").unwrap();
    press(&mut s, &heading, Some(json!(90))).unwrap();
    let height = widget(&panel(&s, "draw"), "Height (m)").unwrap();
    press(&mut s, &height, Some(json!(2.0))).unwrap();
    let (middle, size, yaw) = cuboid(&objects(&s)[0]);
    assert_eq!((size[1], size[2]), (4.5, 2.0));
    assert!((yaw - 90.0).abs() < 1e-9);
    // Taller, the box keeps its floor.
    assert!((middle[2] - 1.0 - CORNER[2]).abs() < 1e-6);
    assert_eq!(steps(&s), ["Draw box", "Change box", "Change box", "Change box"]);
    // No size is refused.
    let length = widget(&panel(&s, "draw"), "Length (m)").unwrap();
    assert!(press(&mut s, &length, Some(json!(0))).is_err());
    for _ in 0..3 {
        ctrl(&mut s, "z");
    }
    assert_eq!(cuboid(&objects(&s)[0]).1, before);
}
