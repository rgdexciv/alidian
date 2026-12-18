mod common;

use common::{las_bytes, las_has_rgb, lzf_store, read_all, sample, P};
use alidian_core::cloud::{Attrs, Points};
use alidian_core::io::{self, Format, IoError, OpenOpts};
use std::io::Cursor;

fn open(bytes: Vec<u8>, format: Format) -> Result<Box<dyn io::PointSource>, IoError> {
    io::open(Box::new(Cursor::new(bytes)), format, &OpenOpts::default())
}

fn close(a: f32, b: f64) -> bool {
    (f64::from(a) - b).abs() < 1e-3
}

// --- LAS -------------------------------------------------------------------

#[test]
fn las_formats_0_to_10_round_trip() {
    for format in 0u8..=10 {
        let minor = match format {
            0..=3 => 2,
            4 | 5 => 3,
            _ => 4,
        };
        let src = sample(250, true);
        let bytes = las_bytes(minor, format, &src, 0.001, [0.0; 3], None);
        let (pts, info) = read_all(bytes, Format::Las, [0.0; 3], 100);
        assert_eq!(pts.pos.len(), src.len(), "format {format}");
        assert_eq!(info.count, Some(250), "format {format}");
        assert!(info.warnings.is_empty(), "format {format}: {:?}", info.warnings);
        assert_eq!(info.attrs.contains(Attrs::RGB), las_has_rgb(format), "format {format}");
        assert!(info.attrs.contains(Attrs::INTENSITY | Attrs::CLASS | Attrs::RETURNS));
        for (i, p) in src.iter().enumerate() {
            assert!(close(pts.pos[i][0], p.x) && close(pts.pos[i][1], p.y) && close(pts.pos[i][2], p.z), "format {format} point {i}");
            assert_eq!(pts.intensity[i], p.intensity, "format {format} point {i}");
            assert_eq!(pts.class[i], p.class, "format {format} point {i}");
            assert_eq!(pts.ret[i], p.rn | p.nr << 4, "format {format} point {i}");
            assert_eq!(pts.index[i], i as u32);
            if las_has_rgb(format) {
                let want = [(p.rgb[0] >> 8) as u8, (p.rgb[1] >> 8) as u8, (p.rgb[2] >> 8) as u8];
                assert_eq!(pts.rgb[i], want, "format {format} point {i}");
            }
        }
        if !las_has_rgb(format) {
            assert!(pts.rgb.is_empty(), "format {format} has no colour column");
        }
    }
}

#[test]
fn las_colour_written_as_8_bit_is_kept_as_is() {
    let src = sample(50, false);
    let (pts, _) = read_all(las_bytes(2, 2, &src, 0.001, [0.0; 3], None), Format::Las, [0.0; 3], 1000);
    for (i, p) in src.iter().enumerate() {
        assert_eq!(pts.rgb[i], [p.rgb[0] as u8, p.rgb[1] as u8, p.rgb[2] as u8]);
    }
}

#[test]
fn las_utm_coordinates_keep_millimetres() {
    let p = P { x: 500_000.123, y: 4_649_776.224, z: 120.5, intensity: 1, class: 2, rn: 1, nr: 1, rgb: [0; 3] };
    let bytes = las_bytes(2, 0, &[p], 0.001, [500_000.0, 4_649_000.0, 0.0], None);
    let origin = [500_000.0, 4_649_776.0, 0.0];
    let (pts, info) = read_all(bytes, Format::Las, origin, 10);
    assert!((f64::from(pts.pos[0][0]) - 0.123).abs() < 1e-4, "x is {}", pts.pos[0][0]);
    assert!((f64::from(pts.pos[0][1]) - 0.224).abs() < 1e-4, "y is {}", pts.pos[0][1]);
    assert!((f64::from(pts.pos[0][2]) - 120.5).abs() < 1e-4);
    let b = info.bounds.expect("LAS headers carry bounds");
    assert!((b.min[0] - 500_000.123).abs() < 1e-9 && (b.max[1] - 4_649_776.224).abs() < 1e-9);
    assert!((info.anchor[0] - 500_000.123).abs() < 1.0);
}

#[test]
fn las_truncated_file_returns_partial_and_warning() {
    let mut bytes = las_bytes(2, 1, &sample(100, false), 0.001, [0.0; 3], None);
    let cut = 35 * 28 + 14; // 35 records and half of another
    bytes.truncate(bytes.len() - cut);
    let (pts, info) = read_all(bytes, Format::Las, [0.0; 3], 30);
    assert_eq!(pts.pos.len(), 64);
    assert_eq!(info.count, Some(64));
    assert_eq!(info.warnings.len(), 1, "{:?}", info.warnings);
    assert!(info.warnings[0].contains("100") && info.warnings[0].contains("64"), "{}", info.warnings[0]);
}

#[test]
fn las_count_larger_than_file_does_not_panic() {
    let bytes = las_bytes(4, 6, &sample(10, false), 0.001, [0.0; 3], Some(4_000_000_000_000));
    let (pts, info) = read_all(bytes, Format::Las, [0.0; 3], 4096);
    assert_eq!(pts.pos.len(), 10);
    assert_eq!(info.warnings.len(), 1);
}

#[test]
fn las_with_zero_count_in_header_reads_what_is_there() {
    let bytes = las_bytes(2, 0, &sample(7, false), 0.001, [0.0; 3], Some(0));
    let (pts, _) = read_all(bytes, Format::Las, [0.0; 3], 4096);
    assert_eq!(pts.pos.len(), 7);
}

#[test]
fn las_bad_headers_are_errors() {
    assert!(matches!(open(b"LASF too short".to_vec(), Format::Las), Err(IoError::Format(_))));
    let mut not_las = las_bytes(2, 0, &sample(3, false), 0.001, [0.0; 3], None);
    not_las[0] = b'X';
    assert!(matches!(open(not_las, Format::Las), Err(IoError::Format(_))));
    let mut short_record = las_bytes(2, 3, &sample(3, false), 0.001, [0.0; 3], None);
    short_record[105..107].copy_from_slice(&10u16.to_le_bytes());
    assert!(matches!(open(short_record, Format::Las), Err(IoError::Format(_))));
    let mut bad_format = las_bytes(2, 0, &sample(3, false), 0.001, [0.0; 3], None);
    bad_format[104] = 42;
    assert!(matches!(open(bad_format, Format::Las), Err(IoError::Unsupported(_))));
    let mut zero_scale = las_bytes(2, 0, &sample(3, false), 0.001, [0.0; 3], None);
    zero_scale[131..139].copy_from_slice(&f64::NAN.to_le_bytes());
    assert!(matches!(open(zero_scale, Format::Las), Err(IoError::Format(_))));
}

#[test]
fn las_rewind_reads_the_same_points_again() {
    let bytes = las_bytes(2, 2, &sample(40, true), 0.001, [0.0; 3], None);
    let mut src = open(bytes, Format::Las).unwrap();
    let mut first = Points::default();
    while src.read([0.0; 3], 16, &mut first).unwrap() > 0 {}
    src.rewind().unwrap();
    let mut second = Points::default();
    while src.read([0.0; 3], 7, &mut second).unwrap() > 0 {}
    assert_eq!(first, second);
    assert_eq!(first.pos.len(), 40);
}

// --- PLY -------------------------------------------------------------------

const PLY_PROPS: &str = "property double x\nproperty double y\nproperty double z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nproperty float scalar_Intensity\nproperty uchar classification\n";

fn ply_ascii(pts: &[P]) -> Vec<u8> {
    let mut s = format!("ply\nformat ascii 1.0\ncomment made by a test\nelement vertex {}\n{PLY_PROPS}element face 0\nproperty list uchar int vertex_indices\nend_header\n", pts.len());
    for p in pts {
        s += &format!("{} {} {} {} {} {} {} {}\n", p.x, p.y, p.z, p.rgb[0], p.rgb[1], p.rgb[2], f32::from(p.intensity), p.class);
    }
    s.into_bytes()
}

fn ply_binary(pts: &[P], big: bool) -> Vec<u8> {
    let order = if big { "binary_big_endian" } else { "binary_little_endian" };
    let mut out = format!("ply\nformat {order} 1.0\nelement vertex {}\n{PLY_PROPS}end_header\n", pts.len()).into_bytes();
    for p in pts {
        for v in [p.x, p.y, p.z] {
            out.extend_from_slice(&if big { v.to_be_bytes() } else { v.to_le_bytes() });
        }
        out.extend_from_slice(&[p.rgb[0] as u8, p.rgb[1] as u8, p.rgb[2] as u8]);
        let i = f32::from(p.intensity);
        out.extend_from_slice(&if big { i.to_be_bytes() } else { i.to_le_bytes() });
        out.push(p.class);
    }
    out
}

fn check_ply(bytes: Vec<u8>, src: &[P], label: &str) {
    let (pts, info) = read_all(bytes, Format::Ply, [0.0; 3], 64);
    assert_eq!(pts.pos.len(), src.len(), "{label}");
    assert_eq!(info.count, Some(src.len() as u64), "{label}");
    assert!(info.bounds.is_none(), "PLY has no bounds in its header");
    assert!(info.attrs.contains(Attrs::RGB | Attrs::INTENSITY | Attrs::CLASS), "{label}");
    assert!(!info.attrs.contains(Attrs::RETURNS), "{label}");
    assert!(info.warnings.is_empty(), "{label}: {:?}", info.warnings);
    for (i, p) in src.iter().enumerate() {
        assert!(close(pts.pos[i][0], p.x) && close(pts.pos[i][1], p.y) && close(pts.pos[i][2], p.z), "{label} point {i}");
        assert_eq!(pts.rgb[i], [p.rgb[0] as u8, p.rgb[1] as u8, p.rgb[2] as u8], "{label} point {i}");
        assert_eq!(pts.intensity[i], p.intensity, "{label} point {i}");
        assert_eq!(pts.class[i], p.class, "{label} point {i}");
    }
    assert!(pts.ret.is_empty());
}

#[test]
fn ply_ascii_and_binary_le_be() {
    let src = sample(150, false);
    check_ply(ply_ascii(&src), &src, "ascii");
    check_ply(ply_binary(&src, false), &src, "little endian");
    check_ply(ply_binary(&src, true), &src, "big endian");
}

#[test]
fn ply_truncated_binary_returns_partial_and_warning() {
    let mut bytes = ply_binary(&sample(20, false), false);
    bytes.truncate(bytes.len() - 5 * 32 - 3);
    let (pts, info) = read_all(bytes, Format::Ply, [0.0; 3], 64);
    assert_eq!(pts.pos.len(), 14);
    assert_eq!(info.warnings.len(), 1);
}

#[test]
fn ply_without_xyz_or_with_a_broken_header_is_an_error() {
    let no_xyz = b"ply\nformat ascii 1.0\nelement vertex 1\nproperty float a\nend_header\n1\n".to_vec();
    assert!(matches!(open(no_xyz, Format::Ply), Err(IoError::Format(_))));
    let no_end = b"ply\nformat ascii 1.0\nelement vertex 1\nproperty float x\n".to_vec();
    assert!(matches!(open(no_end, Format::Ply), Err(IoError::Format(_))));
    let bad_type = b"ply\nformat ascii 1.0\nelement vertex 1\nproperty quaternion x\nend_header\n".to_vec();
    assert!(matches!(open(bad_type, Format::Ply), Err(IoError::Format(_))));
}

#[test]
fn ply_float_colours_from_0_to_1_become_bytes() {
    let s = "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\nproperty float z\nproperty float red\nproperty float green\nproperty float blue\nend_header\n0 0 0 1.0 0.5 0.0\n1 1 1 0.25 0.75 1.0\n";
    let (pts, _) = read_all(s.as_bytes().to_vec(), Format::Ply, [0.0; 3], 64);
    assert_eq!(pts.rgb, vec![[255, 128, 0], [64, 191, 255]]);
}

// --- PCD -------------------------------------------------------------------

fn pcd_header(n: usize, data: &str) -> String {
    format!("# .PCD v0.7 - Point Cloud Data file format\nVERSION 0.7\nFIELDS x y z rgb intensity label\nSIZE 4 4 4 4 4 4\nTYPE F F F U F U\nCOUNT 1 1 1 1 1 1\nWIDTH {n}\nHEIGHT 1\nVIEWPOINT 0 0 0 1 0 0 0\nPOINTS {n}\nDATA {data}\n")
}

fn pcd_packed(p: &P) -> u32 {
    u32::from(p.rgb[0]) << 16 | u32::from(p.rgb[1]) << 8 | u32::from(p.rgb[2])
}

fn pcd_ascii(pts: &[P]) -> Vec<u8> {
    let mut s = pcd_header(pts.len(), "ascii");
    for p in pts {
        s += &format!("{} {} {} {} {} {}\n", p.x, p.y, p.z, pcd_packed(p), f32::from(p.intensity), p.class);
    }
    s.into_bytes()
}

fn pcd_rows(pts: &[P]) -> Vec<[[u8; 4]; 6]> {
    pts.iter()
        .map(|p| {
            [
                (p.x as f32).to_le_bytes(),
                (p.y as f32).to_le_bytes(),
                (p.z as f32).to_le_bytes(),
                pcd_packed(p).to_le_bytes(),
                f32::from(p.intensity).to_le_bytes(),
                u32::from(p.class).to_le_bytes(),
            ]
        })
        .collect()
}

fn pcd_binary(pts: &[P]) -> Vec<u8> {
    let mut out = pcd_header(pts.len(), "binary").into_bytes();
    for row in pcd_rows(pts) {
        for field in row {
            out.extend_from_slice(&field);
        }
    }
    out
}

fn pcd_compressed(pts: &[P]) -> Vec<u8> {
    // Compressed PCD stores all x, then all y, and so on.
    let rows = pcd_rows(pts);
    let mut columns = Vec::new();
    for field in 0..6 {
        for row in &rows {
            columns.extend_from_slice(&row[field]);
        }
    }
    let packed = lzf_store(&columns);
    let mut out = pcd_header(pts.len(), "binary_compressed").into_bytes();
    out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(columns.len() as u32).to_le_bytes());
    out.extend_from_slice(&packed);
    out
}

#[test]
fn pcd_ascii_binary_and_compressed() {
    let src = sample(90, false);
    for (label, bytes) in [("ascii", pcd_ascii(&src)), ("binary", pcd_binary(&src)), ("compressed", pcd_compressed(&src))] {
        let (pts, info) = read_all(bytes, Format::Pcd, [0.0; 3], 32);
        assert_eq!(pts.pos.len(), src.len(), "{label}");
        assert!(info.attrs.contains(Attrs::RGB | Attrs::INTENSITY | Attrs::CLASS), "{label}");
        assert!(info.warnings.is_empty(), "{label}: {:?}", info.warnings);
        for (i, p) in src.iter().enumerate() {
            assert!(close(pts.pos[i][0], p.x) && close(pts.pos[i][1], p.y) && close(pts.pos[i][2], p.z), "{label} point {i}");
            assert_eq!(pts.rgb[i], [p.rgb[0] as u8, p.rgb[1] as u8, p.rgb[2] as u8], "{label} point {i}");
            assert_eq!(pts.intensity[i], p.intensity, "{label} point {i}");
            assert_eq!(pts.class[i], p.class, "{label} point {i}");
        }
    }
}

#[test]
fn pcd_drops_nan_points_and_says_so() {
    let mut s = pcd_header(3, "ascii");
    s += "1 2 3 0 0 0\nnan nan nan 0 0 0\n4 5 6 0 0 0\n";
    let (pts, info) = read_all(s.into_bytes(), Format::Pcd, [0.0; 3], 32);
    assert_eq!(pts.pos, vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]);
    assert_eq!(pts.index, vec![0, 2], "the index is the place in the file, gaps included");
    assert_eq!(info.warnings.len(), 1);
    assert!(info.warnings[0].contains('1'));
}

#[test]
fn pcd_bad_files_are_errors() {
    assert!(matches!(open(b"VERSION 0.7\nFIELDS a b\nSIZE 4 4\nTYPE F F\nCOUNT 1 1\nPOINTS 1\nDATA ascii\n1 2\n".to_vec(), Format::Pcd), Err(IoError::Format(_))));
    assert!(matches!(open(b"VERSION 0.7\nFIELDS x y z\nSIZE 4 4\nTYPE F F F\nPOINTS 1\nDATA ascii\n".to_vec(), Format::Pcd), Err(IoError::Format(_))));
    let mut lying = pcd_header(1, "binary_compressed").into_bytes();
    lying.extend_from_slice(&3u32.to_le_bytes());
    lying.extend_from_slice(&4_000_000_000u32.to_le_bytes());
    lying.extend_from_slice(&[0, 1, 2]);
    assert!(open(lying, Format::Pcd).and_then(|mut s| s.read([0.0; 3], 10, &mut Points::default())).is_err());
}

// --- XYZ -------------------------------------------------------------------

#[test]
fn xyz_detects_delimiter_and_header() {
    let cases: [(&str, &str); 5] = [
        ("comma with header", "x,y,z,intensity,r,g,b\n1.5,2.5,3.5,100,255,128,0\n4,5,6,200,1,2,3\n"),
        ("space, no header", "1.5 2.5 3.5 100 255 128 0\n4 5 6 200 1 2 3\n"),
        ("semicolon with header", "X;Y;Z;Intensity;Red;Green;Blue\n1.5;2.5;3.5;100;255;128;0\n4;5;6;200;1;2;3\n"),
        ("tab, windows line ends", "1.5\t2.5\t3.5\t100\t255\t128\t0\r\n4\t5\t6\t200\t1\t2\t3\r\n"),
        ("header in another order", "r g b z y x intensity\n255 128 0 3.5 2.5 1.5 100\n1 2 3 6 5 4 200\n"),
    ];
    for (label, text) in cases {
        let (pts, info) = read_all(text.as_bytes().to_vec(), Format::Xyz, [0.0; 3], 64);
        assert_eq!(pts.pos, vec![[1.5, 2.5, 3.5], [4.0, 5.0, 6.0]], "{label}");
        assert_eq!(pts.intensity, vec![100, 200], "{label}");
        assert_eq!(pts.rgb, vec![[255, 128, 0], [1, 2, 3]], "{label}");
        assert!(info.warnings.is_empty(), "{label}: {:?}", info.warnings);
        assert_eq!(info.count, None, "a text file does not say how many points it has");
    }
}

#[test]
fn xyz_with_three_or_six_columns() {
    let (pts, info) = read_all(b"1 2 3\n4 5 6\n".to_vec(), Format::Xyz, [0.0; 3], 64);
    assert_eq!(pts.pos.len(), 2);
    assert!(pts.rgb.is_empty() && pts.intensity.is_empty());
    assert_eq!(info.attrs, Attrs::default());
    let (pts, _) = read_all(b"1 2 3 10 20 30\n4 5 6 40 50 60\n".to_vec(), Format::Xyz, [0.0; 3], 64);
    assert_eq!(pts.rgb, vec![[10, 20, 30], [40, 50, 60]]);
    assert!(pts.intensity.is_empty());
}

#[test]
fn xyz_skips_nan_inf_and_blank_rows() {
    let text = "# survey of the yard\n1 2 3\n\nnan 5 6\n7 8 9\n   \n10 inf 12\n13 14 15\n";
    let (pts, info) = read_all(text.as_bytes().to_vec(), Format::Xyz, [0.0; 3], 2);
    assert_eq!(pts.pos, vec![[1.0, 2.0, 3.0], [7.0, 8.0, 9.0], [13.0, 14.0, 15.0]]);
    assert_eq!(pts.index, vec![0, 2, 4]);
    assert_eq!(info.warnings.len(), 1, "{:?}", info.warnings);
    assert!(info.warnings[0].starts_with("2 "), "{}", info.warnings[0]);
}

#[test]
fn xyz_skips_rows_that_are_not_numbers_or_are_too_short() {
    let text = "1 2 3\nhello world again\n4 5\n6 7 8\n";
    let (pts, info) = read_all(text.as_bytes().to_vec(), Format::Xyz, [0.0; 3], 64);
    assert_eq!(pts.pos, vec![[1.0, 2.0, 3.0], [6.0, 7.0, 8.0]]);
    assert!(info.warnings[0].starts_with("2 "));
}

#[test]
fn xyz_pts_file_with_a_count_line() {
    let text = "3\n1 2 3 -2048 10 20 30\n4 5 6 0 40 50 60\n7 8 9 2047 70 80 90\n";
    let (pts, info) = read_all(text.as_bytes().to_vec(), Format::Xyz, [0.0; 3], 64);
    assert_eq!(pts.pos.len(), 3);
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    assert!(pts.intensity[0] < pts.intensity[1] && pts.intensity[1] < pts.intensity[2], "{:?}", pts.intensity);
}

#[test]
fn xyz_keeps_millimetres_at_survey_coordinates() {
    let text = "500000.123 4649776.224 120.5\n";
    let (pts, info) = read_all(text.as_bytes().to_vec(), Format::Xyz, [500_000.0, 4_649_776.0, 0.0], 64);
    assert!((f64::from(pts.pos[0][0]) - 0.123).abs() < 1e-4);
    assert!((f64::from(pts.pos[0][1]) - 0.224).abs() < 1e-4);
    assert!((info.anchor[0] - 500_000.123).abs() < 1e-6, "the anchor is the first point");
}

#[test]
fn xyz_rewind_starts_over() {
    let mut src = open(b"x y z\n1 2 3\n4 5 6\n".to_vec(), Format::Xyz).unwrap();
    let mut a = Points::default();
    while src.read([0.0; 3], 1, &mut a).unwrap() > 0 {}
    src.rewind().unwrap();
    let mut b = Points::default();
    while src.read([0.0; 3], 10, &mut b).unwrap() > 0 {}
    assert_eq!(a, b);
    assert_eq!(a.pos.len(), 2);
}

// --- every format ----------------------------------------------------------

#[test]
fn empty_file_is_an_error_not_a_panic() {
    for format in [Format::Las, Format::Laz, Format::Ply, Format::Pcd, Format::Xyz, Format::E57] {
        assert!(open(Vec::new(), format).is_err(), "{format:?}");
    }
}

#[test]
fn sniff_by_magic_then_extension() {
    let las = las_bytes(2, 0, &sample(1, false), 0.001, [0.0; 3], None);
    assert_eq!(io::sniff(&las, "anything.bin"), Some(Format::Las));
    let mut laz = las.clone();
    laz[104] |= 0x80;
    assert_eq!(io::sniff(&laz, "anything.bin"), Some(Format::Laz));
    assert_eq!(io::sniff(b"ply\nformat ascii 1.0\n", "a.txt"), Some(Format::Ply));
    assert_eq!(io::sniff(b"# .PCD v0.7\n", "a.txt"), Some(Format::Pcd));
    assert_eq!(io::sniff(b"VERSION 0.7\nFIELDS x y z\n", "a"), Some(Format::Pcd));
    assert_eq!(io::sniff(b"ASTM-E57\x01\x00\x00\x00", "a"), Some(Format::E57));
    assert_eq!(io::sniff(b"1 2 3\n", "cloud.XYZ"), Some(Format::Xyz));
    assert_eq!(io::sniff(b"1 2 3\n", "cloud.csv"), Some(Format::Xyz));
    assert_eq!(io::sniff(b"1 2 3\n", "cloud.pts"), Some(Format::Xyz));
    assert_eq!(io::sniff(b"", "cloud.laz"), Some(Format::Laz));
    assert_eq!(io::sniff(b"", "cloud.e57"), Some(Format::E57));
    assert_eq!(io::sniff(b"\x89PNG\r\n", "photo.png"), None);
    assert_eq!(io::sniff(b"", ""), None);
}

#[test]
fn garbage_never_panics() {
    let mut state = 0x1234_5678_9ABC_DEF0_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let prefixes: [(&[u8], Format); 5] = [
        (b"LASF", Format::Las),
        (b"ply\nformat binary_little_endian 1.0\nelement vertex 9\nproperty float x\nproperty float y\nproperty float z\nend_header\n", Format::Ply),
        (b"VERSION 0.7\nFIELDS x y z\nSIZE 4 4 4\nTYPE F F F\nCOUNT 1 1 1\nPOINTS 9\nDATA binary_compressed\n", Format::Pcd),
        (b"1 2 3\n", Format::Xyz),
        (b"ply\nformat ascii 1.0\nelement vertex 9\nproperty float x\nproperty float y\nproperty float z\nend_header\n", Format::Ply),
    ];
    for round in 0..300 {
        let (prefix, format) = prefixes[round % prefixes.len()];
        let mut bytes = prefix.to_vec();
        let extra = (next() % 600) as usize;
        for _ in 0..extra {
            bytes.push((next() >> 24) as u8);
        }
        if let Ok(mut src) = open(bytes, format) {
            let mut pts = Points::default();
            for _ in 0..50 {
                match src.read([0.0; 3], 64, &mut pts) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            assert!(pts.pos.iter().flatten().all(|v| v.is_finite()), "round {round}: a non-finite point got through");
            let n = pts.pos.len();
            assert!([pts.rgb.len(), pts.intensity.len(), pts.class.len(), pts.ret.len()].iter().all(|&c| c == 0 || c == n), "round {round}: ragged columns");
            assert_eq!(pts.index.len(), n);
        }
    }
}

/// A LAS file with one variable-length record placed after its header.
fn with_vlr(mut bytes: Vec<u8>, user: &str, record: u16, data: &[u8]) -> Vec<u8> {
    let header = usize::from(u16::from_le_bytes([bytes[94], bytes[95]]));
    let mut vlr = vec![0u8; 54];
    vlr[2..2 + user.len()].copy_from_slice(user.as_bytes());
    vlr[18..20].copy_from_slice(&record.to_le_bytes());
    vlr[20..22].copy_from_slice(&(data.len() as u16).to_le_bytes());
    vlr.extend_from_slice(data);
    let points_at = u32::from_le_bytes(bytes[96..100].try_into().unwrap()) + vlr.len() as u32;
    bytes[96..100].copy_from_slice(&points_at.to_le_bytes());
    bytes[100..104].copy_from_slice(&1u32.to_le_bytes());
    bytes.splice(header..header, vlr);
    bytes
}

#[test]
fn the_origin_comes_from_the_points_when_header_bounds_lie() {
    let pts: Vec<P> = sample(50, false)
        .into_iter()
        .map(|mut p| {
            p.x += 512_000.0;
            p.y += 4_180_000.0;
            p
        })
        .collect();
    let good = las_bytes(2, 1, &pts, 0.001, [512_000.0, 4_180_000.0, 0.0], None);
    let near = |a: [f64; 3]| (a[0] - pts[0].x).abs() < 1.0 && (a[1] - pts[0].y).abs() < 1.0;

    // Bounds all zero, as some writers leave them.
    let mut zeroed = good.clone();
    zeroed[179..227].fill(0);
    let src = open(zeroed, Format::Las).unwrap();
    assert!(near(src.info().anchor), "{:?}", src.info().anchor);
    assert!(src.info().warnings.iter().any(|w| w.contains("bounds")), "{:?}", src.info().warnings);

    // Bounds that are a box somewhere else.
    let mut elsewhere = good.clone();
    for axis in 0..3 {
        elsewhere[179 + axis * 16..187 + axis * 16].copy_from_slice(&1.0f64.to_le_bytes());
        elsewhere[187 + axis * 16..195 + axis * 16].copy_from_slice(&0.0f64.to_le_bytes());
    }
    let src = open(elsewhere, Format::Las).unwrap();
    assert!(near(src.info().anchor));
    assert!(src.info().bounds.is_none(), "bounds that do not hold the points are dropped");

    let src = open(good, Format::Las).unwrap();
    assert!(near(src.info().anchor) && src.info().warnings.is_empty() && src.info().bounds.is_some());
}

#[test]
fn coordinate_system_records_are_kept() {
    let keys: Vec<u8> = (0..32u8).collect();
    let bytes = with_vlr(las_bytes(2, 1, &sample(20, false), 0.001, [0.0; 3], None), "LASF_Projection", 34735, &keys);
    let src = open(bytes, Format::Las).unwrap();
    assert_eq!(src.info().crs.len(), 1);
    assert_eq!((src.info().crs[0].user.as_str(), src.info().crs[0].record), ("LASF_Projection", 34735));
    assert_eq!(src.info().crs[0].data, keys);
    let (points, _) = read_all(with_vlr(las_bytes(2, 1, &sample(20, false), 0.001, [0.0; 3], None), "LASF_Projection", 34735, &keys), Format::Las, [0.0; 3], 7);
    assert_eq!(points.len(), 20, "the points still read after the record");

    let other = with_vlr(las_bytes(2, 1, &sample(5, false), 0.001, [0.0; 3], None), "SomeVendor", 1, b"x");
    assert!(open(other, Format::Las).unwrap().info().crs.is_empty(), "only coordinate systems are kept");
}

#[test]
fn a_text_file_says_which_column_holds_what_and_can_be_read_another_way() {
    use alidian_core::io::XyzColumns;
    // Six numbers a row and no header: read as colour by default, though they may be normals.
    let six = b"1 2 3 0.1 0.2 0.9\n4 5 6 0.0 1.0 0.0\n".to_vec();
    let src = open(six.clone(), Format::Xyz).unwrap();
    let layout = src.info().layout.clone().expect("a text file has a layout");
    assert_eq!(layout.roles, ["x", "y", "z", "red", "green", "blue"]);
    assert_eq!(layout.names, ["Column 1", "Column 2", "Column 3", "Column 4", "Column 5", "Column 6"]);
    assert_eq!(layout.sample, ["1", "2", "3", "0.1", "0.2", "0.9"]);
    assert!(src.info().attrs.contains(Attrs::RGB));

    let roles: Vec<String> = ["x", "y", "z", "skip", "skip", "skip"].iter().map(|s| s.to_string()).collect();
    let columns = XyzColumns::from_roles(&roles).unwrap();
    let src = io::open(Box::new(Cursor::new(six)), Format::Xyz, &OpenOpts { xyz_columns: Some(columns) }).unwrap();
    assert!(!src.info().attrs.contains(Attrs::RGB), "read again with the last three skipped");
    assert_eq!(src.info().layout.as_ref().unwrap().roles, roles);

    let named = open(b"x y z nx ny nz\n1 2 3 0 0 1\n".to_vec(), Format::Xyz).unwrap();
    assert_eq!(named.info().layout.as_ref().unwrap().names, ["x", "y", "z", "nx", "ny", "nz"]);

    let refuse = |r: &[&str]| XyzColumns::from_roles(&r.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap_err();
    assert!(refuse(&["x", "y", "skip"]).contains("z"));
    assert!(refuse(&["x", "x", "y", "z"]).contains("twice"));
    assert!(refuse(&["x", "y", "z", "red"]).contains("red, green and blue"));
    assert!(refuse(&["x", "y", "z", "depth"]).contains("depth"));
}
