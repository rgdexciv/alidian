//! PLY point clouds: text, little-endian and big-endian binary.

use super::rows::{Row, RowReader, RowVals, Rows, Shape, CLASS, INTENSITY, R};
use super::{Buffered, IoError, Num, PointSource, ReadSeek};

const MAX_HEADER_LINES: usize = 10_000;
/// Marks a text column that feeds no slot.
const NO_SLOT: u8 = 8;

#[derive(Clone, Copy, PartialEq)]
enum Encoding {
    Ascii,
    Little,
    Big,
}

#[derive(Clone, Copy)]
struct Slot {
    ty: Num,
    /// Byte offset inside a binary record.
    at: usize,
}

struct Element {
    name: String,
    count: u64,
    /// `None` is a list property, whose size varies from row to row.
    props: Vec<(String, Option<Num>)>,
}

fn num(name: &str) -> Option<Num> {
    Some(match name {
        "char" | "int8" => Num::I8,
        "uchar" | "uint8" => Num::U8,
        "short" | "int16" => Num::I16,
        "ushort" | "uint16" => Num::U16,
        "int" | "int32" => Num::I32,
        "uint" | "uint32" => Num::U32,
        "float" | "float32" => Num::F32,
        "double" | "float64" => Num::F64,
        _ => return None,
    })
}

/// Which row slot a property name feeds.
fn slot_of(name: &str) -> Option<usize> {
    let name = name.to_ascii_lowercase();
    Some(match name.as_str() {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        "red" | "r" | "diffuse_red" => R,
        "green" | "g" | "diffuse_green" => R + 1,
        "blue" | "b" | "diffuse_blue" => R + 2,
        "class" | "classification" | "label" | "scalar_classification" | "scalar_label" => CLASS,
        _ if name.contains("intensity") || name == "reflectance" => INTENSITY,
        _ => return None,
    })
}

fn bad(message: &str) -> IoError {
    IoError::Format(message.into())
}

struct PlyRows {
    r: Buffered,
    encoding: Encoding,
    /// Where the vertex rows start (binary), or where the header ends (text).
    data_at: u64,
    /// Text lines of other elements to skip before the vertices.
    skip_lines: u64,
    slots: [Option<Slot>; 8],
    col_slot: Vec<u8>,
    promised: u64,
    count: u64,
    next: u64,
    short: Option<(u64, u64)>,
    record: Vec<u8>,
    line: Vec<u8>,
}

pub fn open(reader: Box<dyn ReadSeek>) -> Result<Box<dyn PointSource>, IoError> {
    let mut r = Buffered::new(reader)?;
    let mut line = Vec::new();
    if !r.line(&mut line)? || line.trim_ascii() != b"ply" {
        return Err(bad("This is not a PLY file."));
    }
    let mut encoding = None;
    let mut elements: Vec<Element> = Vec::new();
    let mut ended = false;
    for _ in 0..MAX_HEADER_LINES {
        if !r.line(&mut line)? {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        let mut words = text.split_ascii_whitespace();
        match words.next() {
            Some("format") => {
                encoding = Some(match words.next() {
                    Some("ascii") => Encoding::Ascii,
                    Some("binary_little_endian") => Encoding::Little,
                    Some("binary_big_endian") => Encoding::Big,
                    _ => return Err(bad("The PLY header names an unknown format.")),
                });
            }
            Some("element") => {
                let name = words.next().ok_or_else(|| bad("The PLY header has an element with no name."))?;
                let count = words.next().and_then(|n| n.parse().ok()).ok_or_else(|| bad("The PLY header has an element with no count."))?;
                elements.push(Element { name: name.to_string(), count, props: Vec::new() });
            }
            Some("property") => {
                let element = elements.last_mut().ok_or_else(|| bad("The PLY header has a property before any element."))?;
                let kind = words.next().ok_or_else(|| bad("The PLY header has a property with no type."))?;
                if kind == "list" {
                    element.props.push((words.last().unwrap_or("").to_string(), None));
                } else {
                    let ty = num(kind).ok_or_else(|| IoError::Format(format!("The PLY header uses an unknown property type, \"{kind}\".")))?;
                    let name = words.next().ok_or_else(|| bad("The PLY header has a property with no name."))?;
                    element.props.push((name.to_string(), Some(ty)));
                }
            }
            Some("end_header") => {
                ended = true;
                break;
            }
            _ => {}
        }
    }
    if !ended {
        return Err(bad("The PLY header has no end."));
    }
    let encoding = encoding.ok_or_else(|| bad("The PLY header does not say how the data is stored."))?;
    let header_end = r.position();

    let vertex_at = elements.iter().position(|e| e.name == "vertex").ok_or_else(|| bad("This PLY file has no points."))?;
    let (before, rest) = elements.split_at(vertex_at);
    let vertex = &rest[0];

    // Step over any elements stored ahead of the vertices.
    let mut skip_bytes = 0u64;
    let mut skip_lines = 0u64;
    for element in before {
        skip_lines = skip_lines.saturating_add(element.count);
        if encoding != Encoding::Ascii {
            let mut size = 0u64;
            for (_, ty) in &element.props {
                let ty = ty.ok_or_else(|| IoError::Unsupported("This PLY file stores lists ahead of its points, which is not supported.".into()))?;
                size += ty.size() as u64;
            }
            skip_bytes = skip_bytes.saturating_add(size.saturating_mul(element.count));
        }
    }

    let mut slots: [Option<Slot>; 8] = [None; 8];
    let mut col_slot = Vec::with_capacity(vertex.props.len());
    let mut stride = 0usize;
    for (name, ty) in &vertex.props {
        let ty = ty.ok_or_else(|| IoError::Unsupported("This PLY file stores a list on every point, which is not supported.".into()))?;
        let slot = slot_of(name).filter(|&s| slots[s].is_none());
        if let Some(s) = slot {
            slots[s] = Some(Slot { ty, at: stride });
        }
        col_slot.push(slot.map_or(NO_SLOT, |s| s as u8));
        stride += ty.size();
    }
    if slots[..3].iter().any(Option::is_none) {
        return Err(bad("This PLY file has no x, y and z on its points."));
    }

    let rows = PlyRows {
        r,
        encoding,
        data_at: if encoding == Encoding::Ascii { header_end } else { header_end.saturating_add(skip_bytes) },
        skip_lines: if encoding == Encoding::Ascii { skip_lines } else { 0 },
        slots,
        col_slot,
        promised: vertex.count,
        count: vertex.count,
        next: 0,
        short: None,
        record: vec![0; stride],
        line: Vec::new(),
    };
    let mut rows = rows;
    rows.rewind()?;
    Ok(Box::new(Rows::open(rows, Vec::new())?))
}

impl PlyRows {
    fn stop_short(&mut self) -> Row {
        self.short = Some((self.promised, self.next));
        self.count = self.next;
        Row::End
    }
}

impl RowReader for PlyRows {
    fn shape(&self) -> Shape {
        let has = |s: usize| self.slots[s].is_some();
        let float = |s: usize| self.slots[s].is_some_and(|slot| slot.ty.is_float());
        Shape {
            rgb: has(R) && has(R + 1) && has(R + 2),
            intensity: has(INTENSITY),
            class: has(CLASS),
            rgb_float: float(R),
            intensity_float: float(INTENSITY),
            count: Some(self.promised),
        }
    }

    fn next_row(&mut self, vals: &mut RowVals) -> Result<Row, IoError> {
        if self.next >= self.count {
            return Ok(Row::End);
        }
        if self.encoding == Encoding::Ascii {
            loop {
                if !self.r.line(&mut self.line)? {
                    return Ok(self.stop_short());
                }
                if !self.line.trim_ascii().is_empty() {
                    break;
                }
            }
            self.next += 1;
            let Ok(text) = std::str::from_utf8(&self.line) else {
                return Ok(Row::Skip);
            };
            *vals = [0.0; 8];
            let mut have = 0u8;
            for (col, token) in text.split_ascii_whitespace().enumerate() {
                let Some(&slot) = self.col_slot.get(col) else {
                    break;
                };
                if slot != NO_SLOT {
                    if let Ok(v) = token.parse::<f64>() {
                        vals[usize::from(slot)] = v;
                        have |= 1 << slot;
                    }
                }
            }
            return Ok(if have & 7 == 7 { Row::Point } else { Row::Skip });
        }
        if self.r.read(&mut self.record)? < self.record.len() {
            return Ok(self.stop_short());
        }
        self.next += 1;
        let big = self.encoding == Encoding::Big;
        for (k, slot) in self.slots.iter().enumerate() {
            vals[k] = slot.map_or(0.0, |s| s.ty.get(&self.record, s.at, big));
        }
        Ok(Row::Point)
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.r.seek(self.data_at)?;
        for _ in 0..self.skip_lines {
            if !self.r.line(&mut self.line)? {
                break;
            }
        }
        self.next = 0;
        self.count = self.promised;
        self.short = None;
        Ok(())
    }

    fn shortfall(&self) -> Option<(u64, u64)> {
        self.short
    }
}
