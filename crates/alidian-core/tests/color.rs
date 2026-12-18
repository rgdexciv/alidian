use alidian_core::color::{self, Mode};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::ramp::{self, Ramp};
use alidian_core::session::Session;
use alidian_core::settings::Settings;
use serde_json::{json, Value};

fn built(n: usize, rgb: bool, intensity: bool) -> Built {
    let points: Vec<[f64; 3]> = (0..n).map(|i| [(i % 50) as f64, (i / 50) as f64, (i % 11) as f64 * 0.5]).collect();
    let mut src = MemSource::new(points);
    if rgb {
        src = src.with_rgb((0..n).map(|i| [(i % 255) as u8, 10, 20]).collect());
    }
    if intensity {
        src = src.with_intensity((0..n).map(|i| (i % 1000) as u16 + 500).collect());
    }
    octree::build(&mut src, &BuildOpts { grid: 16, max_leaf: 400, max_depth: 10 }, &mut |_| {}).unwrap()
}

fn open(b: &Built) -> (Session, u32) {
    let mut s = Session::new();
    s.run("view.motion", &json!({ "on": false })).unwrap();
    let scene = s.scene_open("a", b.tree.clone());
    (s, scene)
}

fn load_all(s: &mut Session, scene: u32, b: &Built) {
    s.min_px = 0.0;
    for _ in 0..1000 {
        s.update(1.5, 900.0);
        let wanted = s.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (_, node) in wanted {
            s.node_load(scene, node, b.chunks[node as usize].clone());
        }
    }
    s.update(1.5, 900.0);
}

fn look(s: &Session) -> Value {
    serde_json::from_str(&s.snapshot("look")).unwrap()
}

// --- ramps -----------------------------------------------------------------

#[test]
fn ramp_sample_clamps_outside_0_1_and_blends_between_stops() {
    let r = Ramp::new("two", vec![(0.0, [0, 0, 0]), (1.0, [200, 100, 50])]);
    assert_eq!(r.sample(-5.0), [0, 0, 0]);
    assert_eq!(r.sample(7.0), [200, 100, 50]);
    assert_eq!(r.sample(0.5), [100, 50, 25]);
    assert_eq!(r.sample(f32::NAN), [0, 0, 0], "a value that is not a number takes the low end");
}

#[test]
fn ramp_with_one_stop_is_constant_and_with_none_is_grey() {
    let one = Ramp::new("one", vec![(0.4, [9, 8, 7])]);
    assert_eq!(one.sample(0.0), [9, 8, 7]);
    assert_eq!(one.sample(1.0), [9, 8, 7]);
    let none = Ramp::new("none", Vec::new());
    assert_eq!(none.sample(0.3), none.sample(0.9));
    assert_eq!(none.lut().len(), 256);
}

#[test]
fn ramp_stops_are_sorted_and_kept_between_0_and_1() {
    let r = Ramp::new("mixed", vec![(0.9, [3, 3, 3]), (-2.0, [1, 1, 1]), (0.5, [2, 2, 2]), (f32::NAN, [9, 9, 9]), (4.0, [4, 4, 4])]);
    let positions: Vec<f32> = r.stops().iter().map(|s| s.0).collect();
    assert_eq!(positions, [0.0, 0.5, 0.9, 1.0], "sorted, clamped, and the stop that is not a number dropped");
    assert_eq!(r.sample(0.0), [1, 1, 1]);
    assert_eq!(r.sample(1.0), [4, 4, 4]);
}

#[test]
fn the_lookup_table_runs_from_the_first_stop_to_the_last() {
    for r in ramp::builtin() {
        let lut = r.lut();
        let stops = r.stops();
        assert!(stops.len() >= 2, "{} has at least two stops", r.name());
        assert_eq!(&lut[0][..3], &stops[0].1);
        assert_eq!(&lut[255][..3], &stops[stops.len() - 1].1);
        assert!(lut.iter().all(|c| c[3] == 255));
    }
    let names: Vec<&str> = ramp::builtin().iter().map(|r| r.name()).collect();
    assert!(names.len() >= 4);
    let mut unique = names.clone();
    unique.dedup();
    assert_eq!(unique.len(), names.len());
}

// --- ranges ----------------------------------------------------------------

#[test]
fn percentile_range_ignores_the_odd_outlier() {
    let mut values: Vec<f32> = (0..1000).map(|i| i as f32 * 0.01).collect();
    values.push(9999.0);
    values.push(-9999.0);
    let (lo, hi) = color::percentile_range(&mut values);
    assert!(lo > -1.0 && lo < 0.5, "{lo}");
    assert!(hi > 9.5 && hi < 11.0, "{hi}");
}

#[test]
fn percentile_range_of_constant_data_is_not_zero_width() {
    let (lo, hi) = color::percentile_range(&mut vec![7.0; 100]);
    assert!(hi > lo, "{lo}..{hi}");
    assert!(lo <= 7.0 && hi >= 7.0);
    let (lo, hi) = color::percentile_range(&mut Vec::new());
    assert!(hi > lo);
    let (lo, hi) = color::percentile_range(&mut vec![f32::NAN, f32::INFINITY, 2.0, 4.0]);
    assert!(lo.is_finite() && hi.is_finite() && hi > lo);
}

// --- modes -----------------------------------------------------------------

#[test]
fn the_colour_mode_starts_from_what_the_cloud_has() {
    let (s, _) = open(&built(2000, true, true));
    assert_eq!(s.color_mode(), Mode::Rgb);
    let (s, _) = open(&built(2000, false, true));
    assert_eq!(s.color_mode(), Mode::Intensity);
    let (s, _) = open(&built(2000, false, false));
    assert_eq!(s.color_mode(), Mode::Height);
    assert_eq!(Session::new().color_mode(), Mode::Height, "with nothing open, height is the safe choice");
}

#[test]
fn a_mode_the_cloud_cannot_show_is_refused_with_a_reason() {
    let (mut s, _) = open(&built(2000, false, false));
    let err = s.run("color.mode", &json!({ "mode": "rgb" })).unwrap_err();
    assert!(err.to_lowercase().contains("colour"), "{err}");
    assert_eq!(s.color_mode(), Mode::Height);
    assert!(s.run("color.mode", &json!({ "mode": "plaid" })).is_err());
    s.run("color.mode", &json!({ "mode": "distance" })).unwrap();
    assert_eq!(s.color_mode(), Mode::Distance);
    s.run("color.mode", &json!({ "mode": "single" })).unwrap();
    assert_eq!(s.color_mode(), Mode::Single);
    let available: Vec<String> = look(&s)["modes"].as_array().unwrap().iter().filter(|m| m["available"] == true).map(|m| m["id"].as_str().unwrap().to_string()).collect();
    // Painted labels need nothing of the cloud: always there.
    assert_eq!(available, ["height", "distance", "single", "label"]);
}

#[test]
fn the_height_and_intensity_ranges_come_from_the_cloud_once_its_root_is_in() {
    let b = built(4000, false, true);
    let (mut s, scene) = open(&b);
    s.run("color.mode", &json!({ "mode": "intensity" })).unwrap();
    assert_eq!(look(&s)["range"]["auto"], true);
    load_all(&mut s, scene, &b);
    let range = &look(&s)["range"];
    let (lo, hi) = (range["min"].as_f64().unwrap(), range["max"].as_f64().unwrap());
    assert!(lo >= 500.0 && lo < 600.0, "{lo}");
    assert!(hi > 1400.0 && hi <= 1499.0, "{hi}");

    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    let range = &look(&s)["range"];
    assert!(range["min"].as_f64().unwrap() >= 0.0 && range["max"].as_f64().unwrap() <= 5.0);
    assert_eq!(range["unit"], "m");

    // A range set by hand holds until it is given back.
    s.run("color.range", &json!({ "min": 1.0, "max": 2.5 })).unwrap();
    assert_eq!(look(&s)["range"], json!({ "min": 1.0, "max": 2.5, "auto": false, "unit": "m" }));
    assert!(s.run("color.range", &json!({ "min": 3.0, "max": 3.0 })).is_err(), "a range needs some width");
    assert!(s.run("color.range", &json!({ "min": 3.0 })).is_err());
    s.run("color.range_auto", &Value::Null).unwrap();
    assert_eq!(look(&s)["range"]["auto"], true);
}

#[test]
fn what_the_renderer_needs_for_a_mode() {
    let b = built(4000, true, true);
    let (mut s, scene) = open(&b);
    load_all(&mut s, scene, &b);
    let paint = s.paint();
    assert_eq!(paint.mode, Mode::Rgb);
    s.run("color.mode", &json!({ "mode": "height" })).unwrap();
    let paint = s.paint();
    assert_eq!(paint.mode, Mode::Height);
    assert!(paint.range[1] > paint.range[0]);
    s.run("color.single", &json!({ "rgb": [10, 200, 30] })).unwrap();
    assert_eq!(s.paint().single, [10, 200, 30]);
    assert!(s.run("color.single", &json!({ "rgb": [10, 200] })).is_err());
    assert!(s.run("color.single", &json!({ "rgb": [10, 200, 999] })).is_err());
}

#[test]
fn class_colours_cover_every_class_and_ground_is_earthy() {
    let table = color::class_colours();
    assert_eq!(table.len(), 256);
    let ground = table[2];
    assert!(ground[0] > ground[2], "ground leans brown, not blue: {ground:?}");
    let water = table[9];
    assert!(water[2] > water[0], "water leans blue: {water:?}");
    assert!(table.iter().all(|c| c[3] == 255));
    assert_ne!(table[200], [0, 0, 0, 255], "classes with no standard meaning still get a visible colour");
}

// --- choosing and saving ramps ---------------------------------------------

#[test]
fn ramps_can_be_chosen_saved_and_deleted_but_built_in_ones_are_safe() {
    let mut s = Session::new();
    let first = look(&s)["ramp"].as_str().unwrap().to_string();
    assert!(s.run("color.ramp", &json!({ "name": "no such ramp" })).is_err());
    s.run("color.ramp", &json!({ "name": "Heat" })).unwrap();
    assert_eq!(look(&s)["ramp"], "Heat");
    s.run("color.next_ramp", &Value::Null).unwrap();
    assert_ne!(look(&s)["ramp"], "Heat");

    s.run("ramp.save", &json!({ "name": "Site", "stops": [[0.0, [0, 0, 255]], [1.0, [255, 0, 0]]] })).unwrap();
    assert_eq!(look(&s)["ramp"], "Site", "a ramp just saved is the one in use");
    let ramps = look(&s)["ramps"].clone();
    let site = ramps.as_array().unwrap().iter().find(|r| r["name"] == "Site").unwrap();
    assert_eq!(site["builtin"], false);
    assert_eq!(site["stops"], json!([[0.0, [0, 0, 255]], [1.0, [255, 0, 0]]]));
    assert_eq!(s.paint().ramp[0], [0, 0, 255, 255]);
    assert_eq!(s.paint().ramp[255], [255, 0, 0, 255]);

    assert!(s.run("ramp.save", &json!({ "name": "Heat", "stops": [[0.0, [1, 1, 1]]] })).is_err(), "a built-in name is taken");
    assert!(s.run("ramp.save", &json!({ "name": " ", "stops": [[0.0, [1, 1, 1]]] })).is_err());
    assert!(s.run("ramp.save", &json!({ "name": "Empty", "stops": [] })).is_err());
    assert!(s.run("ramp.save", &json!({ "name": "Bad", "stops": [[0.0, [1, 1]]] })).is_err());
    assert!(s.run("ramp.save", &json!({ "name": "Bad", "stops": "red" })).is_err());
    assert!(s.run("ramp.delete", &json!({ "name": "Heat" })).is_err());

    let saved = s.settings().to_json();
    let mut fresh = Session::new();
    fresh.apply_settings(Settings::from_json(&saved));
    assert_eq!(look(&fresh)["ramp"], "Site");

    s.run("ramp.delete", &json!({ "name": "Site" })).unwrap();
    assert_eq!(look(&s)["ramp"], first, "deleting the ramp in use falls back to the default");
    assert!(look(&s)["ramps"].as_array().unwrap().iter().all(|r| r["name"] != "Site"));
}

// --- point look ------------------------------------------------------------

#[test]
fn the_coarsest_points_on_screen_are_grown_to_close_the_gaps() {
    let b = built(6000, false, false);
    let (mut s, scene) = open(&b);
    s.min_px = 0.0;
    s.update(1.5, 900.0);
    s.node_wanted();
    s.node_load(scene, 0, b.chunks[0].clone());
    s.update(1.5, 900.0);
    let port = &s.viewports()[0];
    assert_eq!(port.draw.len(), 1);
    assert!(port.sizes[0] > 0.0, "the root alone has nothing finer over it, so it fills its own gaps");
    assert!((port.sizes[0] - b.tree.spacing).abs() < 1e-6);

    load_all(&mut s, scene, &b);
    let port = &s.viewports()[0];
    assert_eq!(port.sizes.len(), port.draw.len());
    assert_eq!(port.sizes[0], 0.0, "with its children drawn, the root's points stay small");
    let grown = port.sizes.iter().filter(|&&size| size > 0.0).count();
    assert!(grown > 0 && grown < port.sizes.len());

    s.run("look.adaptive", &json!({ "on": false })).unwrap();
    s.update(1.5, 900.0);
    assert!(s.viewports()[0].sizes.iter().all(|&size| size == 0.0));
}

#[test]
fn look_settings_change_are_remembered_and_kept_in_range() {
    let mut s = Session::new();
    let rev = s.revision("look");
    s.run("look.edl", &json!({ "strength": 1.5 })).unwrap();
    assert_ne!(s.revision("look"), rev);
    assert_eq!(look(&s)["edl"], 1.5);
    s.run("look.edl", &json!({ "strength": 50 })).unwrap();
    assert_eq!(look(&s)["edl"], 3.0);
    s.run("look.edl_toggle", &Value::Null).unwrap();
    assert_eq!(look(&s)["edl"], 0.0);
    s.run("look.edl_toggle", &Value::Null).unwrap();
    assert!(look(&s)["edl"].as_f64().unwrap() > 0.0);
    s.run("look.theme", &json!({ "name": "light" })).unwrap();
    assert_eq!(look(&s)["theme"], "light");
    assert!(s.run("look.theme", &json!({ "name": "sepia" })).is_err());
    assert_ne!(s.paint().background, Session::new().paint().background);

    let saved = s.settings().to_json();
    let mut fresh = Session::new();
    fresh.apply_settings(Settings::from_json(&saved));
    assert_eq!(look(&fresh)["theme"], "light");
    assert_eq!(look(&fresh)["adaptive"], true);

    let odd = Settings::from_json(r#"{"edl": -4, "theme": "plaid", "ramp": "gone", "single": [1, 2, 3], "ramps": [{"name": "Heat", "stops": []}, {"name": "Mine", "stops": [[0.0, [1, 2, 3]], [1.0, [4, 5, 6]]]}]}"#);
    assert_eq!(odd.edl, 0.0);
    assert_eq!(odd.theme, "dark");
    assert_eq!(odd.ramp, Settings::default().ramp, "a ramp that no longer exists falls back");
    assert_eq!(odd.ramps.len(), 1, "a saved ramp that shadows a built-in one is dropped");
    assert_eq!(odd.ramps[0].name(), "Mine");
}
