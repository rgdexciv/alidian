mod common;

use common::read_all;
use alidian_core::clip::{Clip, Keep, Shape};
use alidian_core::cloud::{Attrs, Points};
use alidian_core::export::{self, Job};
use alidian_core::io::{Format, IoError};
use alidian_core::measure::{Kind, Measure, Units};

const ORIGIN: [f64; 3] = [512_000.0, 4_649_000.0, 100.0];

/// Two nodes' worth of points with every attribute.
fn chunks(n: usize, full: bool) -> Vec<Points> {
    let mut a = Points::default();
    let mut b = Points::default();
    for i in 0..n {
        let to = if i % 3 == 0 { &mut a } else { &mut b };
        to.pos.push([i as f32 * 0.25, (i % 17) as f32 * 1.5, (i % 5) as f32 * 0.2]);
        to.index.push(i as u32);
        if full {
            to.rgb.push([(i % 251) as u8, (i % 241) as u8, (i % 239) as u8]);
            to.intensity.push((i * 37 % 65000) as u16);
            to.class.push((i % 19) as u8);
            to.ret.push(1 + (i % 3) as u8 | 3 << 4);
        }
    }
    vec![a, b]
}

fn attrs(full: bool) -> Attrs {
    if full {
        Attrs::RGB | Attrs::INTENSITY | Attrs::CLASS | Attrs::RETURNS
    } else {
        Attrs::default()
    }
}

fn run(format: Format, chunks: &[Points], full: bool, clips: &[Clip]) -> Vec<u8> {
    let job = Job { chunks, origin: ORIGIN, attrs: attrs(full), clips, crs: &[], painted: None };
    export::export(&job, format, &mut |_| {}).expect("the export writes")
}

/// Every point of the chunks as (world position, rgb, intensity, class), in order.
fn flat(chunks: &[Points]) -> Vec<([f64; 3], [u8; 3], u16, u8)> {
    let mut out = Vec::new();
    for c in chunks {
        for i in 0..c.pos.len() {
            let world = [0, 1, 2].map(|k| ORIGIN[k] + f64::from(c.pos[i][k]));
            out.push((world, c.rgb.get(i).copied().unwrap_or([0; 3]), c.intensity.get(i).copied().unwrap_or(0), c.class.get(i).copied().unwrap_or(0)));
        }
    }
    out
}

fn check(format: Format, tolerance: f64) {
    for full in [true, false] {
        let src = chunks(500, full);
        let bytes = run(format, &src, full, &[]);
        let (back, info) = read_all(bytes, format, ORIGIN, 128);
        let want = flat(&src);
        assert_eq!(back.pos.len(), want.len(), "{format:?} full={full}");
        assert!(info.warnings.is_empty(), "{format:?}: {:?}", info.warnings);
        assert_eq!(info.attrs.contains(Attrs::RGB), full, "{format:?}");
        for (i, (world, rgb, intensity, class)) in want.iter().enumerate() {
            for k in 0..3 {
                let got = ORIGIN[k] + f64::from(back.pos[i][k]);
                assert!((got - world[k]).abs() <= tolerance, "{format:?} point {i} axis {k}: {got} vs {}", world[k]);
            }
            if full {
                assert_eq!(back.rgb[i], *rgb, "{format:?} point {i}");
                assert_eq!(back.intensity[i], *intensity, "{format:?} point {i}");
                assert_eq!(back.class[i], *class, "{format:?} point {i}");
            }
        }
    }
}

#[test]
fn las_export_reads_back_identical() {
    check(Format::Las, 0.0006);
    // Return numbers survive too, and the file says what it is.
    let src = chunks(60, true);
    let bytes = run(Format::Las, &src, true, &[]);
    assert_eq!(&bytes[0..4], b"LASF");
    assert_eq!((bytes[24], bytes[25]), (1, 4), "LAS 1.4");
    assert_eq!(bytes[104], 7, "point format 7 carries colour");
    let (back, info) = read_all(bytes, Format::Las, ORIGIN, 1000);
    assert_eq!(back.ret[0], src[0].ret[0]);
    let bounds = info.bounds.expect("the header carries bounds");
    assert!((bounds.min[0] - ORIGIN[0]).abs() < 1e-6 && bounds.max[0] > ORIGIN[0] + 14.0);
    assert_eq!(run(Format::Las, &chunks(10, false), false, &[])[104], 6, "without colour, point format 6");
}

#[test]
fn ply_export_reads_back_identical() {
    check(Format::Ply, 1e-6);
}

#[test]
fn pcd_export_reads_back_identical() {
    check(Format::Pcd, 1e-6);
}

#[test]
fn xyz_export_reads_back_within_1e_3() {
    check(Format::Xyz, 1e-3);
    let text = String::from_utf8(run(Format::Xyz, &chunks(3, true), true, &[])).unwrap();
    assert_eq!(text.lines().next(), Some("x y z intensity r g b class"));
    assert!(text.lines().nth(1).unwrap().starts_with("512000.000 4649000.000 100.000 "));
}

#[test]
fn export_applies_clips() {
    let src = chunks(900, true);
    let clip = Clip { id: 1, name: String::new(), shape: Shape::Box { center: [ORIGIN[0] + 50.0, ORIGIN[1] + 12.0, ORIGIN[2]], half: [25.0, 100.0, 100.0], yaw: 0.0 }, keep: Keep::Inside, on: true };
    let bytes = run(Format::Las, &src, true, std::slice::from_ref(&clip));
    let (back, info) = read_all(bytes, Format::Las, ORIGIN, 1000);
    let expected = flat(&src).iter().filter(|p| clip.shows(p.0)).count();
    assert!(expected > 0 && expected < 900);
    assert_eq!(back.pos.len(), expected);
    assert_eq!(info.count, Some(expected as u64), "the header counts only what was written");
    assert!(back.pos.iter().all(|p| p[0] >= 24.99 && p[0] <= 75.01));
    let off = Clip { on: false, ..clip };
    assert_eq!(read_all(run(Format::Ply, &src, true, &[off]), Format::Ply, ORIGIN, 1000).0.pos.len(), 900);
}

#[test]
fn export_of_zero_points_writes_a_valid_empty_file() {
    for format in [Format::Las, Format::Ply, Format::Pcd] {
        let bytes = run(format, &[], false, &[]);
        let (back, info) = read_all(bytes, format, ORIGIN, 10);
        assert_eq!(back.pos.len(), 0, "{format:?}");
        assert_eq!(info.count, Some(0), "{format:?}");
    }
    assert_eq!(String::from_utf8(run(Format::Xyz, &[], false, &[])).unwrap(), "x y z\n");
}

#[test]
fn formats_that_cannot_be_written_say_what_to_use_instead() {
    let job = Job { chunks: &[], origin: ORIGIN, attrs: Attrs::default(), clips: &[], crs: &[], painted: None };
    for format in [Format::Laz, Format::E57] {
        let err = export::export(&job, format, &mut |_| {}).unwrap_err();
        assert!(matches!(&err, IoError::Unsupported(m) if m.contains("LAS")), "{err:?}");
    }
}

#[test]
fn progress_rises_to_one() {
    let src = chunks(2000, true);
    let job = Job { chunks: &src, origin: ORIGIN, attrs: attrs(true), clips: &[], crs: &[], painted: None };
    let mut seen = Vec::new();
    export::export(&job, Format::Ply, &mut |p| seen.push(p)).unwrap();
    assert!(seen.windows(2).all(|w| w[1] >= w[0]));
    assert_eq!(seen.last(), Some(&1.0));
}

#[test]
fn clips_travel_as_json() {
    let clips = vec![
        Clip { id: 3, name: "Bay".into(), shape: Shape::Polygon { ring: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], z: Some((1.0, 2.0)) }, keep: Keep::Outside, on: true },
        Clip { id: 4, name: "Cut".into(), shape: Shape::Slab { point: [1.0, 2.0, 3.0], normal: [0.0, 1.0, 0.0], thickness: 0.5 }, keep: Keep::Inside, on: false },
    ];
    let text = export::clips_to_json(&clips);
    assert_eq!(export::clips_from_json(&text), clips);
    assert_eq!(export::clips_from_json("not json"), Vec::<Clip>::new(), "bad text means no clips, not a crash");
}

#[test]
fn measurements_as_a_table() {
    let mut d = Measure::new(1, Kind::Distance, vec![[0.0, 0.0, 0.0], [3.0, 0.0, 4.0]]);
    d.name = "Kerb, \"north\"".into();
    let mut p = Measure::new(2, Kind::Point, vec![[512_000.5, 4_649_000.25, 100.125]]);
    p.name = "Peg".into();
    let csv = export::measures_csv(&[d, p], &Units::default());
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "name,kind,value,amount,points");
    assert_eq!(lines[1], "\"Kerb, \"\"north\"\"\",distance,Length,5.000 m,\"0.000 0.000 0.000; 3.000 0.000 4.000\"");
    assert!(lines.iter().any(|l| l.starts_with("Peg,point,X,512000.500,")));
    assert_eq!(export::measures_csv(&[], &Units::default()), "name,kind,value,amount,points\n");
}

#[test]
fn las_export_keeps_the_coordinate_system_reserves_its_size_and_reads_back() {
    use alidian_core::io::{self as dio, OpenOpts, Vlr};
    let wkt = b"PROJCS[\"WGS 84 / UTM zone 51N\"]".to_vec();
    let crs = vec![Vlr { user: "LASF_Projection".into(), record: 2112, description: "WKT".into(), data: wkt.clone() }];
    let parts = chunks(100, true);
    let job = Job { chunks: &parts, origin: ORIGIN, attrs: attrs(true), clips: &[], crs: &crs, painted: None };
    let bytes = export::export(&job, Format::Las, &mut |_| {}).unwrap();
    assert!(bytes.capacity() - bytes.len() < 64, "the file's size was known before writing it");
    assert_eq!(bytes[6] & 0x10, 0x10, "the WKT bit is set");
    let src = dio::open(Box::new(std::io::Cursor::new(bytes)), Format::Las, &OpenOpts::default()).unwrap();
    assert_eq!(src.info().crs, crs);
    assert_eq!(src.info().count, Some(100));
    assert!(export::note(Format::Las).contains("GPS time"), "what LAS export does not keep is said");
    assert_eq!(export::note(Format::Ply), "saved");
}
