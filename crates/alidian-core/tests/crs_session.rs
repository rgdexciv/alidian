//! The project's coordinate system: said, saved, converted (clouds through
//! their worker, the drawing, measurements, clip boxes, control points),
//! followed by clouds opened later, and refused when it cannot be done.

mod draw_common;

use alidian_core::analysis::register::{rebuild_with, Motion};
use alidian_core::analysis::{Job, Outcome};
use alidian_core::crs::{self, Crs};
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built};
use alidian_core::session::Session;
use draw_common::{message, steps};
use serde_json::{json, Value};

/// A corner of a site near NAMRIA's MMA-56 in Cavite, in PRS92 / PTM zone 3
/// with EGM2008 heights.
const SITE: [f64; 3] = [501_600.0, 1_589_600.0, 60.0];

fn site_at(dx: f64, dy: f64, dz: f64) -> [f64; 3] {
    [SITE[0] + dx, SITE[1] + dy, SITE[2] + dz]
}

fn ptm3() -> Crs {
    Crs::from_epsg(3123, 3855).unwrap()
}

fn utm() -> Crs {
    Crs::from_epsg(32651, 3855).unwrap()
}

/// A flat site 30 by 30 m, a point every metre.
fn site() -> Built {
    let points: Vec<[f64; 3]> = (0..31).flat_map(|y| (0..31).map(move |x| site_at(f64::from(x), f64::from(y), 0.1 * f64::from(x % 3)))).collect();
    octree::build(&mut MemSource::new(points), &BuildOpts::default(), &mut |_| {}).unwrap()
}

fn opened() -> (Session, u32) {
    let mut s = Session::new();
    let scene = s.scene_open("site.las", site().tree);
    (s, scene)
}

/// Run the conversions the session queued as the worker does: every point
/// through `MovedSource`, the index built again.
fn finish_conversions(s: &mut Session) -> Vec<Built> {
    let mut out = Vec::new();
    for (job, _, spec) in s.take_analyses() {
        let job_spec: Job = serde_json::from_str(&spec).unwrap();
        let motion = Motion::of(&job_spec).expect("a conversion").unwrap();
        let converted = rebuild_with(site(), motion, &mut |_| {}).unwrap();
        s.analysis_done_with(job, &serde_json::to_string(&Outcome { message: "Converted.".into(), ..Outcome::default() }).unwrap(), Some(converted.tree.clone())).unwrap();
        out.push(converted);
    }
    out
}

fn project(s: &Session) -> Value {
    serde_json::from_str(&s.project_json()).unwrap()
}

fn near(a: [f64; 3], b: [f64; 3], within: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < within)
}

fn point_of(v: &Value) -> [f64; 3] {
    let a = v.as_array().unwrap();
    [a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()]
}

#[test]
fn a_project_says_its_system_and_keeps_it_in_its_file() {
    let (mut s, _) = opened();
    assert!(project(&s).get("crs").is_none(), "no system until one is said");
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    assert!(message(&s).contains("nothing was moved"), "{}", message(&s));
    let p = project(&s);
    assert_eq!(p["crs"]["system"], json!({ "horizontal": 3123, "vertical": 3855 }));
    assert_eq!(p["crs"]["files"]["site.las"], json!({ "horizontal": 3123, "vertical": 3855 }));
    // Opened again, in a new session: the system comes back.
    let mut t = Session::new();
    t.project_load(&s.project_json(), false).unwrap();
    assert_eq!(project(&t)["crs"], p["crs"]);
    // Said to be none: the key goes.
    s.run("crs.set", &json!({ "horizontal": 0 })).unwrap();
    assert!(project(&s).get("crs").is_none());
    // Only systems in metres.
    let degrees = s.run("crs.set", &json!({ "horizontal": 4683 })).unwrap_err();
    assert!(degrees.contains("metres"), "{degrees}");
    // A damaged member is refused, and nothing changes.
    let mut bad = project(&s);
    bad["crs"] = json!({ "system": { "horizontal": 27700 } });
    assert!(t.project_load(&bad.to_string(), false).unwrap_err().contains("coordinate system"));
    assert_eq!(project(&t)["crs"], p["crs"]);
}

#[test]
fn converting_moves_the_drawing_measurements_clips_control_points_and_clouds() {
    let (mut s, scene) = opened();
    let line = [site_at(2.0, 2.0, 0.0), site_at(25.0, 9.0, 1.0)];
    let polygon = [site_at(3.0, 3.0, 0.0), site_at(9.0, 3.0, 0.0), site_at(9.0, 9.0, 0.0)];
    let target = site_at(12.0, 12.0, 0.0);
    let objects = json!([
        { "id": "obj-line", "name": "Line 1", "shape": { "kind": "polyline", "points": line } },
        { "id": "obj-poly", "name": "Polygon 1", "shape": { "kind": "polygon", "points": polygon } },
        { "id": "obj-box", "name": "Box 1", "shape": { "kind": "cuboid", "center": site_at(15.0, 15.0, 1.5), "size": [4.0, 2.0, 3.0], "yaw": 0.3 } },
    ]);
    let georef = json!([{ "id": 1, "name": "P1", "source": site_at(12.1, 11.9, 0.0), "target": target }]);
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": objects, "measures": [{ "kind": "distance", "name": "D1", "points": line }], "georef": georef }).to_string(), true).unwrap();
    s.run("clip.box", &json!({ "center": site_at(10.0, 10.0, 0.0), "half": [5.0, 3.0, 2.0], "yaw": 20.0 })).unwrap();
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    s.run("crs.convert", &json!({ "horizontal": 32651, "vertical": 3855 })).unwrap();
    assert!(message(&s).contains("Converting site.las"), "{}", message(&s));

    let p = project(&s);
    let conv = |q: [f64; 3]| crs::convert(q, ptm3(), utm()).unwrap();
    // Lines and polygons: every corner converted.
    let got = |id: &str| p["objects"].as_array().unwrap().iter().find(|o| o["id"] == id).unwrap()["shape"].clone();
    for (k, q) in line.iter().enumerate() {
        assert!(near(point_of(&got("obj-line")["points"][k]), conv(*q), 1e-9));
    }
    for (k, q) in polygon.iter().enumerate() {
        assert!(near(point_of(&got("obj-poly")["points"][k]), conv(*q), 1e-9));
    }
    // A box: its corners land where the old corners convert to, within a millimetre.
    let b = got("obj-box");
    let (c, size, yaw) = (point_of(&b["center"]), point_of(&b["size"]), b["yaw"].as_f64().unwrap());
    for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
        let old = [site_at(15.0, 15.0, 1.5)[0] + 2.0 * sx * 0.3f64.cos() - 1.0 * sy * 0.3f64.sin(), site_at(15.0, 15.0, 1.5)[1] + 2.0 * sx * 0.3f64.sin() + 1.0 * sy * 0.3f64.cos(), 61.5];
        let new = [c[0] + 0.5 * size[0] * sx * yaw.cos() - 0.5 * size[1] * sy * yaw.sin(), c[1] + 0.5 * size[0] * sx * yaw.sin() + 0.5 * size[1] * sy * yaw.cos()];
        let want = conv(old);
        assert!((new[0] - want[0]).hypot(new[1] - want[1]) < 0.001, "corner {sx}, {sy}: {new:?} against {want:?}");
    }
    // Grid north turns by about half a degree between PTM zone 3 and UTM 51N
    // here: the convergence Δλ·sin φ is -2° × sin 14.4° in UTM, nearly 0 in zone 3.
    assert!(((yaw - 0.3).to_degrees() + 0.5).abs() < 0.05, "yaw {}", yaw.to_degrees());
    // The measurement and the control point.
    assert!(near(point_of(&p["measures"][0]["points"][1]), conv(line[1]), 1e-9));
    assert!(near(point_of(&p["georef"][0]["target"]), conv(target), 1e-9));
    assert!(near(point_of(&p["georef"][0]["source"]), conv(site_at(12.1, 11.9, 0.0)), 1e-9));
    // The undo steps were in the old system.
    assert!(steps(&s).is_empty(), "{:?}", steps(&s));
    assert_eq!(p["crs"]["system"], json!({ "horizontal": 32651, "vertical": 3855 }));
    // The file is still in PTM zone 3: it is converted each time it opens.
    assert_eq!(p["crs"]["files"]["site.las"], json!({ "horizontal": 3123, "vertical": 3855 }));
    // A second conversion waits for the first.
    assert!(s.run("crs.convert", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap_err().contains("being converted"));

    // The cloud, through its worker.
    let converted = finish_conversions(&mut s);
    assert!(message(&s).contains("is converted to WGS 84 / UTM zone 51N"), "{}", message(&s));
    let tree = &s.scene(scene).unwrap().tree;
    assert_eq!(tree.origin, converted[0].tree.origin);
    let first = converted[0].chunks.iter().find_map(|c| c.index.iter().position(|i| *i == 0).map(|at| c.pos[at])).unwrap();
    let world = [0, 1, 2].map(|k| converted[0].tree.origin[k] + f64::from(first[k]));
    assert!(near(world, conv(site_at(0.0, 0.0, 0.0)), 0.002), "{world:?}");
    // The view's origin went with it: alone, the cloud's own.
    assert_eq!(s.origin(), converted[0].tree.origin);
    assert!(near(s.origin(), conv(SITE), 50.0), "{:?}", s.origin());
    assert!(s.take_analyses().is_empty());
}

#[test]
fn a_cloud_opened_later_follows_the_project() {
    // A project in UTM 51N whose site.las file is in PTM zone 3.
    let file = json!({ "alidian": "project", "version": 1, "crs": { "system": { "horizontal": 32651, "vertical": 3855 }, "files": { "site.las": { "horizontal": 3123, "vertical": 3855 } } } });
    let mut s = Session::new();
    s.project_load(&file.to_string(), false).unwrap();
    let scene = s.scene_open("site.las", site().tree);
    assert!(message(&s).contains("Converting site.las from PRS92 / Philippines zone 3"), "{}", message(&s));
    // Alone, it set the view's origin in its file's system: the origin goes to the project's.
    assert!(near(s.origin(), crs::convert(SITE, ptm3(), utm()).unwrap(), 2.0), "{:?}", s.origin());
    let converted = finish_conversions(&mut s);
    assert_eq!(s.scene(scene).unwrap().tree.origin, converted[0].tree.origin);
    // A cloud the project has not met is taken to be in the project's system.
    let other = s.scene_open("other.las", site().tree);
    assert!(s.take_analyses().is_empty());
    assert_eq!(project(&s)["crs"]["files"]["other.las"], json!({ "horizontal": 32651, "vertical": 3855 }));
    // Saying the project is in another system is refused while site.las shows converted.
    assert!(s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap_err().contains("convert the project"));
    let _ = other;
}

#[test]
fn a_conversion_that_cannot_be_done_changes_nothing() {
    let (mut s, _) = opened();
    assert!(s.run("crs.convert", &json!({ "horizontal": 32651 })).unwrap_err().contains("crs.set"));
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    assert!(s.run("crs.convert", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap_err().contains("already"));
    assert!(s.run("crs.convert", &json!({ "horizontal": 4326 })).unwrap_err().contains("metres"));
    // A line drawn 3,000 km east of zone 3's meridian cannot be converted: nothing moves.
    let far = [[3_500_000.0, 1_589_600.0, 0.0], [3_500_010.0, 1_589_600.0, 0.0]];
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": [{ "id": "obj-far", "name": "Far", "shape": { "kind": "polyline", "points": far } }], "crs": project(&s)["crs"] }).to_string(), false).unwrap();
    let before = s.project_json();
    let why = s.run("crs.convert", &json!({ "horizontal": 32651, "vertical": 3855 })).unwrap_err();
    assert!(why.contains("Far cannot be converted"), "{why}");
    assert_eq!(s.project_json(), before);
    assert!(s.take_analyses().is_empty());
}

#[test]
fn a_cloud_outside_the_philippines_is_not_converted() {
    // The drawing tests' yard is at 512000, 4649000: 42° N in PTM zone 3 terms.
    let mut s = draw_common::open();
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    let why = s.run("crs.convert", &json!({ "horizontal": 32651, "vertical": 3855 })).unwrap_err();
    assert!(why.contains("yard reaches where it cannot be converted"), "{why}");
}

#[test]
fn a_point_is_converted_as_typed() {
    let mut s = Session::new();
    // NAMRIA's MMA-56, PRS92 latitude and longitude to PTM zone 3.
    s.run("crs.point", &json!({ "text": "PRS92: 14 22 28.61221, 121 00 55.86565, 15.386", "to": 3123 })).unwrap();
    assert!(message(&s).contains("501673.684 E, 1589616.030 N"), "{}", message(&s));
    // A grid point with no project system goes to WGS 84.
    s.run("crs.point", &json!({ "text": "PTM 3: 501673.684, 1589616.030, 63.047" })).unwrap();
    assert!(message(&s).contains("in WGS 84") && message(&s).contains("14°22′23.248"), "{}", message(&s));
    // By numbers too.
    s.run("crs.point", &json!({ "point": [121.0, 14.6, 0.0], "from": 4326, "to": 32651 })).unwrap();
    assert!(message(&s).contains("284552.125 E, 1615033.119 N"), "{}", message(&s));
    assert!(s.run("crs.point", &json!({ "text": "Luzon 1911: 1, 2" })).unwrap_err().contains("not a system"));
    assert!(s.run("crs.point", &json!({ "text": "PRS92: north, 121" })).unwrap_err().contains("latitude"));
}

#[test]
fn exports_say_the_project_system() {
    use alidian_core::cloud::Points;
    use alidian_core::draw::export::{dxf, dxf_in, geojson_in};
    use alidian_core::export::{self, Job as ExportJob};
    use alidian_core::io::{self as dio, Format, OpenOpts};
    let (mut s, _) = opened();
    s.project_load(&json!({ "alidian": "project", "version": 1, "objects": [{ "id": "obj-line", "name": "Line 1", "shape": { "kind": "polyline", "points": [site_at(1.0, 1.0, 0.0), site_at(5.0, 1.0, 0.0)] } }] }).to_string(), false).unwrap();
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    let objects: Vec<_> = s.drawing().objects.iter().cloned().collect();
    // DXF: comment lines before its section; without a system, none, as before.
    let text = dxf_in(&objects, s.crs());
    assert!(text.starts_with("999\nAlidian drawing\n999\nCoordinate system: PRS92 / Philippines zone 3 (EPSG:3123)\n999\nHeights: EGM2008 height (EPSG:3855)\n0\nSECTION\n"), "{}", &text[..200]);
    assert!(dxf(&objects).starts_with("0\nSECTION\n"));
    // GeoJSON: its note.
    let g: Value = serde_json::from_str(&geojson_in(&objects, s.crs())).unwrap();
    assert_eq!(g["alidian"]["system"], json!({ "horizontal": 3123, "vertical": 3855 }));
    assert!(g["alidian"]["coordinates"].as_str().unwrap().contains("PRS92 / Philippines zone 3"));
    // LAS: one OGC WKT record in place of the file's, the WKT bit set; read back.
    let records = s.crs().unwrap().las_records();
    let mut part = Points::default();
    part.pos.push([0.0, 0.0, 0.0]);
    part.index.push(0);
    let parts = vec![part];
    let bytes = export::export(&ExportJob { chunks: &parts, origin: SITE, attrs: Default::default(), clips: &[], crs: &records, painted: None }, Format::Las, &mut |_| {}).unwrap();
    assert_eq!(bytes[6] & 0x10, 0x10);
    let src = dio::open(Box::new(std::io::Cursor::new(bytes)), Format::Las, &OpenOpts::default()).unwrap();
    let wkt = String::from_utf8(src.info().crs[0].data.clone()).unwrap();
    assert_eq!(src.info().crs[0].record, 2112);
    assert!(wkt.starts_with("COMPD_CS[\"PRS92 / Philippines zone 3 + EGM2008 height\"") && wkt.ends_with("]]\0"), "{wkt}");
    // The page hands the worker the system as JSON.
    assert_eq!(s.crs_export(), r#"{"horizontal":3123,"vertical":3855}"#);
    s.run("crs.set", &json!({ "horizontal": 0 })).unwrap();
    assert_eq!(s.crs_export(), "");
}

#[test]
fn the_panel_picks_a_system_and_its_buttons_send_it() {
    let (mut s, _) = opened();
    s.run("crs.choose", &json!({ "horizontal": "WGS 84 / UTM zone 51N (EPSG:32651)" })).unwrap();
    s.run("crs.choose", &json!({ "vertical": "Ellipsoidal heights" })).unwrap();
    s.run("crs.set", &json!({ "horizontal": 32651, "vertical": 0 })).unwrap();
    assert_eq!(project(&s)["crs"]["system"], json!({ "horizontal": 32651, "vertical": null }));
    assert!(s.run("crs.choose", &json!({ "horizontal": "PRS92 (EPSG:4683)" })).unwrap_err().contains("metres"));
    assert!(s.run("crs.choose", &json!({ "horizontal": "Luzon 1911" })).is_err());
}

// --- What a file's own records say -------------------------------------------

/// A UTM 51N project, its panel's text, and site.las stating `file` opened in it.
fn utm_project_opening(file: Crs) -> (Session, u32) {
    let mut s = Session::new();
    s.run("crs.set", &json!({ "horizontal": 32651, "vertical": 3855 })).unwrap();
    s.crs_file_records("site.las", &file.las_records());
    let scene = s.scene_open("site.las", site().tree);
    (s, scene)
}

#[test]
fn a_file_that_states_the_project_system_is_recorded() {
    let mut s = Session::new();
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    s.crs_file_records("site.las", &ptm3().las_records());
    s.scene_open("site.las", site().tree);
    assert!(message(&s).contains("site.las says it is in PRS92 / Philippines zone 3 (EPSG:3123), EGM2008 heights (EPSG:3855), as the project."), "{}", message(&s));
    assert_eq!(project(&s)["crs"]["files"]["site.las"], json!({ "horizontal": 3123, "vertical": 3855 }));
    assert!(s.take_analyses().is_empty());
}

#[test]
fn a_file_that_states_another_system_is_not_moved_until_asked() {
    // site.las holds PTM zone 3 coordinates and says so; the project is in UTM 51N.
    let (mut s, scene) = utm_project_opening(ptm3());
    assert!(s.take_analyses().is_empty(), "nothing moves on its own");
    let said = message(&s);
    assert!(said.contains("site.las says it is in PRS92 / Philippines zone 3") && said.contains("but the project is in WGS 84 / UTM zone 51N") && said.contains("Nothing was moved"), "{said}");
    assert!(project(&s)["crs"]["files"].get("site.las").is_none(), "not recorded until said");
    // Converting the project is refused while it is unsettled.
    let why = s.run("crs.convert", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap_err();
    assert!(why.contains("site.las says it is in PRS92 / Philippines zone 3"), "{why}");
    let panels = s.snapshot("panels");
    assert!(panels.contains("Convert from PRS92 / Philippines zone 3") && panels.contains("It is in WGS 84 / UTM zone 51N"), "{panels}");
    // The file is right: convert it.
    s.run("crs.file", &json!({ "name": "site.las", "horizontal": 3123, "vertical": 3855 })).unwrap();
    assert!(message(&s).contains("Converting site.las from PRS92 / Philippines zone 3"), "{}", message(&s));
    assert!(s.run("crs.file", &json!({ "name": "site.las", "horizontal": 3123, "vertical": 3855 })).unwrap_err().contains("being converted"));
    let converted = finish_conversions(&mut s);
    assert_eq!(s.scene(scene).unwrap().tree.origin, converted[0].tree.origin);
    // Alone, the view's origin went with it.
    assert_eq!(s.origin(), converted[0].tree.origin);
    assert!(near(s.origin(), crs::convert(SITE, ptm3(), utm()).unwrap(), 50.0), "{:?}", s.origin());
    assert_eq!(project(&s)["crs"]["files"]["site.las"], json!({ "horizontal": 3123, "vertical": 3855 }));
    assert!(s.snapshot("panels").contains("site.las: its file is in PRS92 / Philippines zone 3, shown converted."));
    assert!(s.run("crs.file", &json!({ "name": "site.las", "horizontal": 32651, "vertical": 3855 })).unwrap_err().contains("was converted from"));
}

#[test]
fn saying_it_is_in_the_project_system_settles_it() {
    let (mut s, _) = utm_project_opening(ptm3());
    s.run("crs.file", &json!({ "name": "site.las", "horizontal": 32651, "vertical": 3855 })).unwrap();
    assert!(message(&s).contains("site.las is taken to be in the project's WGS 84 / UTM zone 51N"), "{}", message(&s));
    assert!(s.take_analyses().is_empty());
    assert_eq!(project(&s)["crs"]["files"]["site.las"], json!({ "horizontal": 32651, "vertical": 3855 }));
    assert!(s.snapshot("panels").contains("site.las: in the project's system."));
    s.run("crs.convert", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
}

#[test]
fn heights_the_file_does_not_state_are_named_on_the_convert_button() {
    let (s, _) = utm_project_opening(Crs::from_epsg(3123, 0).unwrap());
    let panels = s.snapshot("panels");
    assert!(panels.contains("heights taken as egm2008 heights (epsg:3855): the file does not say"), "{panels}");
}

#[test]
fn a_file_stating_a_system_sets_the_pick_when_the_project_has_none() {
    let mut s = Session::new();
    s.crs_file_records("site.las", &Crs::from_epsg(32651, 0).unwrap().las_records());
    s.scene_open("site.las", site().tree);
    assert!(message(&s).contains("site.las says it is in WGS 84 / UTM zone 51N (EPSG:32651), heights not stated. Press Set"), "{}", message(&s));
    assert_eq!(s.crs(), None, "nothing is set until Set is pressed");
    assert!(s.snapshot("panels").contains("Say the coordinates are in WGS 84 / UTM zone 51N (EPSG:32651), EGM2008 heights"));
    s.run("crs.set", &json!({ "horizontal": 32651, "vertical": 3855 })).unwrap();
    assert_eq!(project(&s)["crs"]["files"]["site.las"], json!({ "horizontal": 32651, "vertical": 3855 }));
}

#[test]
fn setting_the_project_system_leaves_a_file_stating_another_unsettled() {
    let mut s = Session::new();
    s.crs_file_records("site.las", &ptm3().las_records());
    s.scene_open("site.las", site().tree);
    s.run("crs.set", &json!({ "horizontal": 32651, "vertical": 3855 })).unwrap();
    let said = message(&s);
    assert!(said.contains("The project is in WGS 84 / UTM zone 51N") && said.contains("site.las says it is in PRS92 / Philippines zone 3"), "{said}");
    assert!(project(&s)["crs"]["files"].get("site.las").is_none());
}

#[test]
fn latitude_and_longitude_or_an_unknown_system_are_only_said() {
    let mut s = Session::new();
    s.crs_file_records("site.las", &Crs::from_epsg(4326, 3855).unwrap().las_records());
    s.scene_open("site.las", site().tree);
    assert!(message(&s).contains("latitude and longitude, and a project is in metres"), "{}", message(&s));
    assert!(s.snapshot("panels").contains("Say the coordinates are in PRS92 / Philippines zone 3"), "the pick is left alone");
    let luzon = alidian_core::io::Vlr { user: "LASF_Projection".into(), record: 2112, description: String::new(), data: br#"PROJCS["Luzon 1911 / Philippines zone III",UNIT["metre",1],AUTHORITY["EPSG","25393"]]"#.to_vec() };
    s.crs_file_records("old.las", &[luzon]);
    s.scene_open("old.las", site().tree);
    assert!(message(&s).contains("old.las says it is in Luzon 1911 / Philippines zone III (EPSG:25393), which Alidian does not know."), "{}", message(&s));
    // With a system, such a file is taken to be in it, and that is said.
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    assert_eq!(project(&s)["crs"]["files"]["old.las"], json!({ "horizontal": 3123, "vertical": 3855 }));
    s.crs_file_records("other.las", &[]);
    s.scene_open("other.las", site().tree);
    assert!(message(&s).contains("other.las names no coordinate system: it is taken to be in the project's PRS92 / Philippines zone 3"), "{}", message(&s));
}

#[test]
fn crs_file_refusals() {
    let (mut s, _) = opened();
    assert!(s.run("crs.file", &json!({ "name": "site.las", "horizontal": 3123 })).unwrap_err().contains("crs.set"));
    s.run("crs.set", &json!({ "horizontal": 3123, "vertical": 3855 })).unwrap();
    assert!(s.run("crs.file", &json!({ "name": "other.las", "horizontal": 3123 })).unwrap_err().contains("No open cloud is called other.las"));
    assert!(s.run("crs.file", &json!({ "name": "site.las" })).is_err());
    assert!(s.run("crs.file", &json!({ "name": "site.las", "horizontal": 27700 })).unwrap_err().contains("not one of the systems"));
}
