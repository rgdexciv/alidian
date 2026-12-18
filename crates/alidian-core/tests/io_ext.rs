//! Readers that lean on outside crates: LAZ and E57. The test files are made
//! with those crates' own writers.

mod common;

use common::{las_bytes, las_has_rgb, read_all, sample, P};
use alidian_core::cloud::{Attrs, Points};
use alidian_core::io::{self, Format, OpenOpts};
use std::io::Cursor;

fn close(a: f32, b: f64) -> bool {
    (f64::from(a) - b).abs() < 1e-3
}

/// Turn an uncompressed LAS file into a LAZ file.
#[cfg(feature = "laz")]
fn laz_from_las(las: &[u8], format: u8) -> Vec<u8> {
    use laz::{LasZipCompressor, LazItemRecordBuilder, LazVlr};
    use std::io::Write;

    let header_size = u16::from_le_bytes([las[94], las[95]]) as usize;
    let points_at = u32::from_le_bytes([las[96], las[97], las[98], las[99]]) as usize;
    let vlr = LazVlr::from_laz_items(LazItemRecordBuilder::default_for_point_format_id(format, 0).unwrap());
    let mut vlr_data = Vec::new();
    vlr.write_to(&mut vlr_data).unwrap();

    let mut header = las[..header_size].to_vec();
    header[104] |= 0x80;
    header[96..100].copy_from_slice(&((header_size + 54 + vlr_data.len()) as u32).to_le_bytes());
    header[100..104].copy_from_slice(&1u32.to_le_bytes());

    let mut out = Cursor::new(header);
    out.set_position(header_size as u64);
    let mut vlr_header = [0u8; 54];
    vlr_header[2..2 + LazVlr::USER_ID.len()].copy_from_slice(LazVlr::USER_ID.as_bytes());
    vlr_header[18..20].copy_from_slice(&LazVlr::RECORD_ID.to_le_bytes());
    vlr_header[20..22].copy_from_slice(&(vlr_data.len() as u16).to_le_bytes());
    out.write_all(&vlr_header).unwrap();
    out.write_all(&vlr_data).unwrap();

    let mut compressor = LasZipCompressor::new(out, vlr).unwrap();
    compressor.compress_many(&las[points_at..]).unwrap();
    compressor.done().unwrap();
    compressor.into_inner().into_inner()
}

#[cfg(feature = "laz")]
#[test]
fn laz_round_trip() {
    for format in [0u8, 1, 2, 3, 6, 7, 8] {
        let minor = if format >= 6 { 4 } else { 2 };
        let src = sample(3000, true);
        let laz = laz_from_las(&las_bytes(minor, format, &src, 0.001, [0.0; 3], None), format);
        assert_eq!(io::sniff(&laz, "x.bin"), Some(Format::Laz));
        let (pts, info) = read_all(laz, Format::Laz, [0.0; 3], 700);
        assert_eq!(pts.pos.len(), src.len(), "format {format}");
        assert_eq!(info.count, Some(3000), "format {format}");
        assert!(info.warnings.is_empty(), "format {format}: {:?}", info.warnings);
        assert_eq!(info.attrs.contains(Attrs::RGB), las_has_rgb(format));
        for (i, p) in src.iter().enumerate() {
            assert!(close(pts.pos[i][0], p.x) && close(pts.pos[i][1], p.y) && close(pts.pos[i][2], p.z), "format {format} point {i}");
            assert_eq!(pts.intensity[i], p.intensity, "format {format} point {i}");
            assert_eq!(pts.class[i], p.class, "format {format} point {i}");
            assert_eq!(pts.ret[i], p.rn | p.nr << 4, "format {format} point {i}");
            assert_eq!(pts.index[i], i as u32);
            if las_has_rgb(format) {
                assert_eq!(pts.rgb[i], [(p.rgb[0] >> 8) as u8, (p.rgb[1] >> 8) as u8, (p.rgb[2] >> 8) as u8], "format {format} point {i}");
            }
        }
    }
}

#[cfg(feature = "laz")]
#[test]
fn laz_opened_as_las_still_reads() {
    let src = sample(100, false);
    let laz = laz_from_las(&las_bytes(2, 0, &src, 0.001, [0.0; 3], None), 0);
    let (pts, _) = read_all(laz, Format::Las, [0.0; 3], 64);
    assert_eq!(pts.pos.len(), 100);
}

#[cfg(feature = "laz")]
#[test]
fn laz_rewind_reads_the_same_points_again() {
    let laz = laz_from_las(&las_bytes(2, 3, &sample(500, true), 0.001, [0.0; 3], None), 3);
    let mut src = io::open(Box::new(Cursor::new(laz)), Format::Laz, &OpenOpts::default()).unwrap();
    let mut first = Points::default();
    while src.read([0.0; 3], 128, &mut first).unwrap() > 0 {}
    src.rewind().unwrap();
    let mut second = Points::default();
    while src.read([0.0; 3], 77, &mut second).unwrap() > 0 {}
    assert_eq!(first.pos.len(), 500);
    assert_eq!(first, second);
}

#[cfg(feature = "laz")]
#[test]
fn laz_cut_short_gives_what_it_can_and_a_warning() {
    let mut laz = laz_from_las(&las_bytes(2, 1, &sample(5000, false), 0.001, [0.0; 3], None), 1);
    laz.truncate(laz.len() * 2 / 3);
    match io::open(Box::new(Cursor::new(laz)), Format::Laz, &OpenOpts::default()) {
        Err(_) => {}
        Ok(mut src) => {
            let mut pts = Points::default();
            loop {
                match src.read([0.0; 3], 512, &mut pts) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            assert!(pts.pos.len() < 5000);
            assert!(!src.info().warnings.is_empty(), "a damaged file must say so");
        }
    }
}

#[cfg(feature = "laz")]
#[test]
fn laz_without_its_description_record_is_an_error() {
    let mut las = las_bytes(2, 0, &sample(5, false), 0.001, [0.0; 3], None);
    las[104] |= 0x80; // claims to be compressed, carries no laszip record
    assert!(io::open(Box::new(Cursor::new(las)), Format::Laz, &OpenOpts::default()).is_err());
}

#[cfg(feature = "e57")]
fn e57_bytes(clouds: &[&[P]]) -> Vec<u8> {
    use e57::{E57Writer, Record, RecordValue};

    let mut buffer = Cursor::new(Vec::new());
    {
        let mut writer = E57Writer::new(&mut buffer, "file-guid").unwrap();
        for (k, pts) in clouds.iter().enumerate() {
            let prototype = vec![
                Record::CARTESIAN_X_F64,
                Record::CARTESIAN_Y_F64,
                Record::CARTESIAN_Z_F64,
                Record::COLOR_RED_U8,
                Record::COLOR_GREEN_U8,
                Record::COLOR_BLUE_U8,
                Record::INTENSITY_U16,
            ];
            let mut cloud = writer.add_pointcloud(&format!("cloud-guid-{k}"), prototype).unwrap();
            for p in pts.iter() {
                cloud
                    .add_point(vec![
                        RecordValue::Double(p.x),
                        RecordValue::Double(p.y),
                        RecordValue::Double(p.z),
                        RecordValue::Integer(i64::from(p.rgb[0])),
                        RecordValue::Integer(i64::from(p.rgb[1])),
                        RecordValue::Integer(i64::from(p.rgb[2])),
                        RecordValue::Integer(i64::from(p.intensity)),
                    ])
                    .unwrap();
            }
            cloud.finalize().unwrap();
        }
        writer.finalize().unwrap();
    }
    buffer.into_inner()
}

#[cfg(feature = "e57")]
#[test]
fn e57_round_trip_over_two_scans() {
    let all = sample(900, false);
    let (a, b) = all.split_at(600);
    let bytes = e57_bytes(&[a, b]);
    assert_eq!(io::sniff(&bytes, "x.bin"), Some(Format::E57));
    let (pts, info) = read_all(bytes, Format::E57, [0.0; 3], 250);
    assert_eq!(pts.pos.len(), 900);
    assert_eq!(info.count, Some(900));
    assert!(info.attrs.contains(Attrs::RGB | Attrs::INTENSITY));
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    for (i, p) in all.iter().enumerate() {
        assert!(close(pts.pos[i][0], p.x) && close(pts.pos[i][1], p.y) && close(pts.pos[i][2], p.z), "point {i}");
        assert_eq!(pts.rgb[i], [p.rgb[0] as u8, p.rgb[1] as u8, p.rgb[2] as u8], "point {i}");
        assert_eq!(pts.intensity[i], p.intensity, "point {i}");
        assert_eq!(pts.index[i], i as u32);
    }
    assert!((info.anchor[0] - all[0].x).abs() < 1e-9);
}

#[cfg(feature = "e57")]
#[test]
fn e57_rewind_reads_the_same_points_again() {
    let all = sample(300, false);
    let bytes = e57_bytes(&[&all[..100], &all[100..]]);
    let mut src = io::open(Box::new(Cursor::new(bytes)), Format::E57, &OpenOpts::default()).unwrap();
    let mut first = Points::default();
    while src.read([0.0; 3], 64, &mut first).unwrap() > 0 {}
    src.rewind().unwrap();
    let mut second = Points::default();
    while src.read([0.0; 3], 1000, &mut second).unwrap() > 0 {}
    assert_eq!(first.pos.len(), 300);
    assert_eq!(first, second);
}

#[cfg(feature = "e57")]
#[test]
fn e57_cut_short_is_an_error_not_a_panic() {
    let mut bytes = e57_bytes(&[&sample(200, false)]);
    bytes.truncate(bytes.len() / 2);
    assert!(io::open(Box::new(Cursor::new(bytes)), Format::E57, &OpenOpts::default()).is_err());
    assert!(io::open(Box::new(Cursor::new(b"ASTM-E57 and then nonsense".to_vec())), Format::E57, &OpenOpts::default()).is_err());
}
