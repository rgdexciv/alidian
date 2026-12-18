//! Writing points back out: LAS, PLY, PCD and text. Every node of a scene is
//! written, not just what is on screen, and clips that are on are applied.
//! Also here: clips as JSON (they travel to the worker that holds the
//! points) and measurements as a table.

use crate::clip::{self, Clip};
use crate::cloud::{Aabb, Attrs, Points};
use crate::io::{Format, IoError, Vlr};
use crate::measure::{Measure, Units};

/// What to write.
pub struct Job<'a> {
    /// The points of every node.
    pub chunks: &'a [Points],
    /// World position the points are relative to.
    pub origin: [f64; 3],
    /// Which attributes the cloud carries.
    pub attrs: Attrs,
    pub clips: &'a [Clip],
    /// The source's coordinate-system records, written into LAS output.
    pub crs: &'a [Vlr],
    /// Painted classes by each point's place in the source (0 where none):
    /// LAS output writes them as the classification, the others as a
    /// `label` field beside the cloud's own class.
    pub painted: Option<&'a [u8]>,
}

/// What is said beside a finished export: LAS output cannot carry
/// everything a LAS input may have held.
pub fn note(format: Format) -> &'static str {
    match format {
        Format::Las => "saved; GPS time, point source and scan angle are not kept",
        _ => "saved",
    }
}

/// A LAS record of the coordinate system, as variable-length (`extended`
/// false, data up to 65,535 bytes) or extended (after the points).
fn las_record(out: &mut Vec<u8>, vlr: &Vlr, extended: bool) {
    let field = |text: &str, len: usize| {
        let mut b = text.as_bytes().to_vec();
        b.resize(len, 0);
        b
    };
    out.extend_from_slice(&[0, 0]);
    out.extend(field(&vlr.user, 16));
    out.extend_from_slice(&vlr.record.to_le_bytes());
    if extended {
        out.extend_from_slice(&(vlr.data.len() as u64).to_le_bytes());
    } else {
        out.extend_from_slice(&(vlr.data.len() as u16).to_le_bytes());
    }
    out.extend(field(&vlr.description, 32));
    out.extend_from_slice(&vlr.data);
}

const LAS_HEADER: usize = 375;
const LAS_SCALE: f64 = 0.001;

/// Write the job as one file. `progress` is called with values rising to 1.
pub fn export(job: &Job<'_>, format: Format, progress: &mut dyn FnMut(f32)) -> Result<Vec<u8>, IoError> {
    if matches!(format, Format::Laz | Format::E57) {
        return Err(IoError::Unsupported(format!("{} files cannot be written. Export LAS instead.", format.name())));
    }
    let world = |p: &[f32; 3]| [0, 1, 2].map(|k| job.origin[k] + f64::from(p[k]));
    let has = |attr: Attrs| job.attrs.contains(attr);
    let (rgb, intensity, class) = (has(Attrs::RGB), has(Attrs::INTENSITY), has(Attrs::CLASS));
    let labelled = job.painted.is_some();

    // Headers want the number of points and their bounds up front.
    let mut count = 0u64;
    let mut bounds = Aabb::EMPTY;
    for chunk in job.chunks {
        for p in &chunk.pos {
            let w = world(p);
            if clip::contains(job.clips, w) {
                count += 1;
                bounds.add(w);
            }
        }
    }
    if bounds.is_empty() {
        bounds = Aabb { min: job.origin, max: job.origin };
    }

    // Records that fit go after the header; bigger ones after the points.
    let (short, long): (Vec<&Vlr>, Vec<&Vlr>) = job.crs.iter().partition(|v| v.data.len() <= usize::from(u16::MAX));
    let short_bytes: usize = short.iter().map(|v| 54 + v.data.len()).sum();
    let long_bytes: usize = long.iter().map(|v| 60 + v.data.len()).sum();
    let n = count as usize;
    let size = match format {
        Format::Las => LAS_HEADER + short_bytes + n * if rgb { 36 } else { 30 } + long_bytes,
        Format::Ply | Format::Pcd => 512 + n * (24 + if rgb { 4 } else { 0 } + if intensity { 2 } else { 0 } + usize::from(class) + usize::from(labelled)),
        _ => 64 + n * 48,
    };
    let mut out: Vec<u8> = Vec::new();
    out.reserve_exact(size);
    match format {
        Format::Las => {
            out.resize(LAS_HEADER, 0);
            if job.crs.iter().any(|v| v.record == 2112) {
                out[6] |= 0x10; // the coordinate system is given as WKT
            }
            out[0..4].copy_from_slice(b"LASF");
            out[24] = 1;
            out[25] = 4;
            for at in [26, 58] {
                out[at..at + 7].copy_from_slice(b"Alidian");
            }
            out[94..96].copy_from_slice(&(LAS_HEADER as u16).to_le_bytes());
            out[96..100].copy_from_slice(&((LAS_HEADER + short_bytes) as u32).to_le_bytes());
            out[100..104].copy_from_slice(&(short.len() as u32).to_le_bytes());
            out[104] = if rgb { 7 } else { 6 };
            out[105..107].copy_from_slice(&(if rgb { 36u16 } else { 30 }).to_le_bytes());
            for axis in 0..3 {
                out[131 + axis * 8..139 + axis * 8].copy_from_slice(&LAS_SCALE.to_le_bytes());
                out[155 + axis * 8..163 + axis * 8].copy_from_slice(&job.origin[axis].to_le_bytes());
                out[179 + axis * 16..187 + axis * 16].copy_from_slice(&bounds.max[axis].to_le_bytes());
                out[187 + axis * 16..195 + axis * 16].copy_from_slice(&bounds.min[axis].to_le_bytes());
            }
            out[247..255].copy_from_slice(&count.to_le_bytes());
            out[255..263].copy_from_slice(&count.to_le_bytes());
            out[243..247].copy_from_slice(&(long.len() as u32).to_le_bytes());
            for vlr in &short {
                las_record(&mut out, vlr, false);
            }
        }
        Format::Ply => {
            let mut header = format!("ply\nformat binary_little_endian 1.0\ncomment written by Alidian\nelement vertex {count}\nproperty double x\nproperty double y\nproperty double z\n");
            if rgb {
                header += "property uchar red\nproperty uchar green\nproperty uchar blue\n";
            }
            if intensity {
                header += "property ushort intensity\n";
            }
            if class {
                header += "property uchar classification\n";
            }
            if labelled {
                header += "property uchar label\n";
            }
            header += "end_header\n";
            out.extend_from_slice(header.as_bytes());
        }
        Format::Pcd => {
            // Each field as name, size in bytes, and type.
            let mut fields: Vec<[&'static str; 3]> = vec![["x", "8", "F"], ["y", "8", "F"], ["z", "8", "F"]];
            if rgb {
                fields.push(["rgb", "4", "U"]);
            }
            if intensity {
                fields.push(["intensity", "2", "U"]);
            }
            // The cloud's own class is the label field, unless painted classes take that name.
            if class {
                fields.push([if labelled { "class" } else { "label" }, "1", "U"]);
            }
            if labelled {
                fields.push(["label", "1", "U"]);
            }
            let column = |k: usize| fields.iter().map(|f| f[k]).collect::<Vec<_>>().join(" ");
            let ones = vec!["1"; fields.len()].join(" ");
            let header = format!(
                "# .PCD v0.7 - Point Cloud Data file format\nVERSION 0.7\nFIELDS {}\nSIZE {}\nTYPE {}\nCOUNT {ones}\nWIDTH {count}\nHEIGHT 1\nVIEWPOINT 0 0 0 1 0 0 0\nPOINTS {count}\nDATA binary\n",
                column(0),
                column(1),
                column(2),
            );
            out.extend_from_slice(header.as_bytes());
        }
        _ => {
            let mut header = String::from("x y z");
            if intensity {
                header += " intensity";
            }
            if rgb {
                header += " r g b";
            }
            if class {
                header += " class";
            }
            if labelled {
                header += " label";
            }
            header += "\n";
            out.extend_from_slice(header.as_bytes());
        }
    }

    let total: usize = job.chunks.iter().map(Points::len).sum();
    let mut done = 0usize;
    for chunk in job.chunks {
        for (i, p) in chunk.pos.iter().enumerate() {
            let w = world(p);
            if !clip::contains(job.clips, w) {
                continue;
            }
            let colour = chunk.rgb.get(i).copied().unwrap_or([255; 3]);
            let strength = chunk.intensity.get(i).copied().unwrap_or(0);
            let label = chunk.class.get(i).copied().unwrap_or(0);
            let painted = job.painted.and_then(|p| p.get(*chunk.index.get(i)? as usize)).copied().unwrap_or(0);
            match format {
                Format::Las => {
                    for k in 0..3 {
                        out.extend_from_slice(&(((w[k] - job.origin[k]) / LAS_SCALE).round() as i32).to_le_bytes());
                    }
                    out.extend_from_slice(&strength.to_le_bytes());
                    // First of one return when the cloud does not say.
                    out.push(chunk.ret.get(i).copied().unwrap_or(0x11));
                    out.push(0);
                    out.push(if painted > 0 { painted } else { label });
                    out.extend_from_slice(&[0u8; 5]); // user data, scan angle, point source
                    out.extend_from_slice(&0f64.to_le_bytes()); // GPS time
                    if rgb {
                        for c in colour {
                            // 8-bit colour spread over LAS's 16 bits.
                            out.extend_from_slice(&(u16::from(c) << 8 | u16::from(c)).to_le_bytes());
                        }
                    }
                }
                Format::Ply | Format::Pcd => {
                    for c in w {
                        out.extend_from_slice(&c.to_le_bytes());
                    }
                    if rgb && format == Format::Ply {
                        out.extend_from_slice(&colour);
                    } else if rgb {
                        out.extend_from_slice(&(u32::from(colour[0]) << 16 | u32::from(colour[1]) << 8 | u32::from(colour[2])).to_le_bytes());
                    }
                    if intensity {
                        out.extend_from_slice(&strength.to_le_bytes());
                    }
                    if class {
                        out.push(label);
                    }
                    if labelled {
                        out.push(painted);
                    }
                }
                _ => {
                    let mut row = format!("{:.3} {:.3} {:.3}", w[0], w[1], w[2]);
                    if intensity {
                        row += &format!(" {strength}");
                    }
                    if rgb {
                        row += &format!(" {} {} {}", colour[0], colour[1], colour[2]);
                    }
                    if class {
                        row += &format!(" {label}");
                    }
                    if labelled {
                        row += &format!(" {painted}");
                    }
                    row.push('\n');
                    out.extend_from_slice(row.as_bytes());
                }
            }
        }
        done += chunk.len();
        if total > 0 {
            progress((done as f32 / total as f32).min(1.0));
        }
    }
    if format == Format::Las && !long.is_empty() {
        let at = out.len() as u64;
        out[235..243].copy_from_slice(&at.to_le_bytes());
        for vlr in &long {
            las_record(&mut out, vlr, true);
        }
    }
    progress(1.0);
    Ok(out)
}

/// The usual file ending for a format.
pub fn extension(format: Format) -> &'static str {
    match format {
        Format::Las => "las",
        Format::Laz => "laz",
        Format::Ply => "ply",
        Format::Pcd => "pcd",
        Format::Xyz => "xyz",
        Format::E57 => "e57",
    }
}

/// A format from its file ending.
pub fn format_named(name: &str) -> Option<Format> {
    [Format::Las, Format::Laz, Format::Ply, Format::Pcd, Format::Xyz, Format::E57].into_iter().find(|f| extension(*f) == name)
}

pub fn clips_to_json(clips: &[Clip]) -> String {
    serde_json::to_string(clips).unwrap_or_else(|_| "[]".to_string())
}

/// Clips from JSON. Text that is not a list of clips gives none.
pub fn clips_from_json(text: &str) -> Vec<Clip> {
    serde_json::from_str(text).unwrap_or_default()
}

fn csv(field: &str, always: bool) -> String {
    if always || field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// Every measurement as comma-separated rows, one row per value.
pub fn measures_csv(measures: &[Measure], units: &Units) -> String {
    let mut out = String::from("name,kind,value,amount,points\n");
    for m in measures {
        // A name must not be taken for a formula by a spreadsheet.
        let name = if m.name.starts_with(['=', '+', '-', '@']) { format!("'{}", m.name) } else { m.name.clone() };
        let points = m.points.iter().map(|p| format!("{:.3} {:.3} {:.3}", p[0], p[1], p[2])).collect::<Vec<_>>().join("; ");
        for (label, text) in units.describe(m) {
            out += &format!("{},{},{label},{},{}\n", csv(&name, false), m.kind.id(), csv(&text, false), csv(&points, true));
        }
    }
    out
}
