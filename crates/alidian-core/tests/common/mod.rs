//! File writers used only by tests. They are written separately from the
//! engine's own exporters on purpose, so a reader bug and a writer bug cannot
//! cancel each other out.
#![allow(dead_code)]

use alidian_core::cloud::Points;
use alidian_core::io::{self, Format, OpenOpts, SourceInfo};
use std::io::Cursor;

/// Open `bytes` and read every point in batches of `batch`.
pub fn read_all(bytes: Vec<u8>, format: Format, origin: [f64; 3], batch: usize) -> (Points, SourceInfo) {
    let mut src = io::open(Box::new(Cursor::new(bytes)), format, &OpenOpts::default()).expect("the file opens");
    let mut pts = Points::default();
    loop {
        let n = src.read(origin, batch, &mut pts).expect("the points read");
        if n == 0 {
            break;
        }
    }
    (pts, src.info().clone())
}

#[derive(Clone, Copy, Debug)]
pub struct P {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub intensity: u16,
    pub class: u8,
    pub rn: u8,
    pub nr: u8,
    pub rgb: [u16; 3],
}

/// `n` points on a slanted line with every attribute varying.
pub fn sample(n: usize, rgb16: bool) -> Vec<P> {
    (0..n)
        .map(|i| {
            let f = i as f64;
            let c = (i % 200) as u16 + 20;
            P {
                x: 10.0 + f * 0.25,
                y: -5.0 + f * 0.125,
                z: 2.0 + f * 0.01,
                intensity: (i * 37 % 60000) as u16,
                class: (i % 20) as u8,
                rn: 1 + (i % 3) as u8,
                nr: 3,
                rgb: if rgb16 { [c * 256, (c + 5) * 256, (c + 9) * 256] } else { [c, c + 5, c + 9] },
            }
        })
        .collect()
}

pub const LAS_RECORD: [u16; 11] = [20, 28, 26, 34, 57, 63, 30, 36, 38, 59, 67];

pub fn las_has_rgb(format: u8) -> bool {
    matches!(format, 2 | 3 | 5 | 7 | 8 | 10)
}

/// A LAS file. `claim` overrides the point count written in the header.
pub fn las_bytes(minor: u8, format: u8, pts: &[P], scale: f64, offset: [f64; 3], claim: Option<u64>) -> Vec<u8> {
    let header_size: u16 = match minor {
        0..=2 => 227,
        3 => 235,
        _ => 375,
    };
    let record = LAS_RECORD[format as usize];
    let mut h = vec![0u8; header_size as usize];
    h[0..4].copy_from_slice(b"LASF");
    h[24] = 1;
    h[25] = minor;
    h[94..96].copy_from_slice(&header_size.to_le_bytes());
    h[96..100].copy_from_slice(&u32::from(header_size).to_le_bytes());
    h[104] = format;
    h[105..107].copy_from_slice(&record.to_le_bytes());
    let n = claim.unwrap_or(pts.len() as u64);
    h[107..111].copy_from_slice(&(n.min(u64::from(u32::MAX)) as u32).to_le_bytes());
    for axis in 0..3 {
        h[131 + axis * 8..139 + axis * 8].copy_from_slice(&scale.to_le_bytes());
        h[155 + axis * 8..163 + axis * 8].copy_from_slice(&offset[axis].to_le_bytes());
    }
    let coords = |axis: usize| pts.iter().map(move |p| [p.x, p.y, p.z][axis]);
    for axis in 0..3 {
        let max = coords(axis).fold(f64::NEG_INFINITY, f64::max);
        let min = coords(axis).fold(f64::INFINITY, f64::min);
        h[179 + axis * 16..187 + axis * 16].copy_from_slice(&max.to_le_bytes());
        h[187 + axis * 16..195 + axis * 16].copy_from_slice(&min.to_le_bytes());
    }
    if minor >= 4 {
        h[247..255].copy_from_slice(&n.to_le_bytes());
    }
    let mut out = h;
    for p in pts {
        let start = out.len();
        for (axis, v) in [p.x, p.y, p.z].into_iter().enumerate() {
            out.extend_from_slice(&(((v - offset[axis]) / scale).round() as i32).to_le_bytes());
        }
        out.extend_from_slice(&p.intensity.to_le_bytes());
        if format < 6 {
            out.push(p.rn | p.nr << 3);
            out.push(p.class);
            out.extend_from_slice(&[0, 0, 0, 0]); // scan angle, user data, point source id
            if matches!(format, 1 | 3 | 4 | 5) {
                out.extend_from_slice(&123.456_f64.to_le_bytes());
            }
        } else {
            out.push(p.rn | p.nr << 4);
            out.push(0);
            out.push(p.class);
            out.extend_from_slice(&[0, 0, 0, 0, 0]); // user data, scan angle, point source id
            out.extend_from_slice(&123.456_f64.to_le_bytes());
        }
        if las_has_rgb(format) {
            for c in p.rgb {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        out.resize(start + record as usize, 0); // near infrared and wave packets
    }
    out
}

/// LZF with literal runs only: valid, just not small.
pub fn lzf_store(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for run in data.chunks(32) {
        out.push(run.len() as u8 - 1);
        out.extend_from_slice(run);
    }
    out
}
