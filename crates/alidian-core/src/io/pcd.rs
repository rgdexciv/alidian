//! PCD (Point Cloud Library) files: text, binary and compressed binary.

use super::rows::{Row, RowReader, RowVals, Rows, Shape, CLASS, INTENSITY, R};
use super::{lzf, take, Buffered, IoError, Num, PointSource, ReadSeek};

const MAX_HEADER_LINES: usize = 64;
const MAX_STRIDE: usize = 1 << 20;

fn bad(message: &str) -> IoError {
    IoError::Format(message.into())
}

#[derive(Clone, Copy)]
struct Slot {
    ty: Num,
    /// Byte offset inside a record (binary).
    at: usize,
    /// Index of the field's first value on a text row.
    token: usize,
    /// Start of the field's block and bytes per point in it (compressed).
    block_at: usize,
    block_step: usize,
}

enum Data {
    Ascii,
    Binary,
    /// Decompressed data, stored field by field rather than point by point.
    Columns(Vec<u8>),
}

struct PcdRows {
    r: Buffered,
    data: Data,
    data_at: u64,
    slots: [Option<Slot>; 8],
    /// Colour packed into one 32-bit value as 0x00RRGGBB.
    packed: Option<Slot>,
    promised: u64,
    count: u64,
    next: u64,
    short: Option<(u64, u64)>,
    record: Vec<u8>,
    line: Vec<u8>,
}

fn num(kind: &str, size: usize) -> Option<Num> {
    Some(match (kind, size) {
        ("F", 4) => Num::F32,
        ("F", 8) => Num::F64,
        ("U", 1) => Num::U8,
        ("U", 2) => Num::U16,
        ("U", 4) => Num::U32,
        ("U", 8) => Num::U64,
        ("I", 1) => Num::I8,
        ("I", 2) => Num::I16,
        ("I", 4) => Num::I32,
        ("I", 8) => Num::I64,
        _ => return None,
    })
}

pub fn open(reader: Box<dyn ReadSeek>) -> Result<Box<dyn PointSource>, IoError> {
    let mut r = Buffered::new(reader)?;
    let mut line = Vec::new();
    let (mut names, mut sizes, mut kinds, mut counts) = (Vec::<String>::new(), Vec::<usize>::new(), Vec::<String>::new(), Vec::<usize>::new());
    let (mut width, mut height, mut points) = (None::<u64>, None::<u64>, None::<u64>);
    let mut mode = None;
    let mut seen = 0;
    while seen < MAX_HEADER_LINES && r.line(&mut line)? {
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        seen += 1;
        let mut words = text.split_ascii_whitespace();
        let key = words.next().unwrap_or("").to_ascii_uppercase();
        let numbers = |words: std::str::SplitAsciiWhitespace<'_>| words.map(|w| w.parse::<usize>().ok()).collect::<Option<Vec<usize>>>();
        match key.as_str() {
            "FIELDS" | "COLUMNS" => names = words.map(str::to_ascii_lowercase).collect(),
            "SIZE" => sizes = numbers(words).ok_or_else(|| bad("The PCD header has a SIZE that is not a number."))?,
            "TYPE" => kinds = words.map(str::to_ascii_uppercase).collect(),
            "COUNT" => counts = numbers(words).ok_or_else(|| bad("The PCD header has a COUNT that is not a number."))?,
            "WIDTH" => width = words.next().and_then(|w| w.parse().ok()),
            "HEIGHT" => height = words.next().and_then(|w| w.parse().ok()),
            "POINTS" => points = words.next().and_then(|w| w.parse().ok()),
            "DATA" => {
                mode = Some(words.next().unwrap_or("").to_ascii_lowercase());
                break;
            }
            _ => {}
        }
    }
    let mode = mode.ok_or_else(|| bad("This is not a PCD file."))?;
    if names.is_empty() || sizes.len() != names.len() || kinds.len() != names.len() {
        return Err(bad("The PCD header's FIELDS, SIZE and TYPE lines do not match."));
    }
    if counts.is_empty() {
        counts = vec![1; names.len()];
    }
    if counts.len() != names.len() {
        return Err(bad("The PCD header's COUNT line does not match its FIELDS."));
    }
    let promised = points
        .or_else(|| width.and_then(|w| w.checked_mul(height.unwrap_or(1))))
        .ok_or_else(|| bad("The PCD header does not say how many points there are."))?;

    let mut slots: [Option<Slot>; 8] = [None; 8];
    let mut packed = None;
    let (mut stride, mut tokens) = (0usize, 0usize);
    let mut widths = Vec::with_capacity(names.len());
    for i in 0..names.len() {
        let ty = num(&kinds[i], sizes[i]).ok_or_else(|| IoError::Format(format!("The PCD header has a field of type {} and size {}, which is not known.", kinds[i], sizes[i])))?;
        let bytes = sizes[i].checked_mul(counts[i]).filter(|b| *b <= MAX_STRIDE).ok_or_else(|| bad("The PCD header describes a point record that is too large."))?;
        let slot = Slot { ty, at: stride, token: tokens, block_at: 0, block_step: bytes };
        let role = match names[i].as_str() {
            "x" => Some(0),
            "y" => Some(1),
            "z" => Some(2),
            "r" | "red" => Some(R),
            "g" | "green" => Some(R + 1),
            "b" | "blue" => Some(R + 2),
            "intensity" | "i" | "reflectance" => Some(INTENSITY),
            "label" | "class" | "classification" => Some(CLASS),
            _ => None,
        };
        if counts[i] >= 1 {
            if let Some(role) = role.filter(|&s| slots[s].is_none()) {
                slots[role] = Some(slot);
            } else if matches!(names[i].as_str(), "rgb" | "rgba") && sizes[i] == 4 && packed.is_none() {
                packed = Some(slot);
            }
        }
        widths.push((i, bytes));
        stride += bytes;
        tokens += counts[i];
        if stride > MAX_STRIDE {
            return Err(bad("The PCD header describes a point record that is too large."));
        }
    }
    if stride == 0 {
        return Err(bad("The PCD header describes points with no data."));
    }
    if slots[..3].iter().any(Option::is_none) {
        return Err(bad("This PCD file has no x, y and z fields."));
    }

    let data_at = r.position();
    let data = match mode.as_str() {
        "ascii" => Data::Ascii,
        "binary" => Data::Binary,
        "binary_compressed" => {
            let mut sizes8 = [0u8; 8];
            if r.read(&mut sizes8)? < 8 {
                return Err(bad("The PCD file ends before its compressed data."));
            }
            let packed_len = u64::from(u32::from_le_bytes(take(&sizes8, 0)));
            let plain_len = u64::from(u32::from_le_bytes(take(&sizes8, 4)));
            let expected = promised.checked_mul(stride as u64).filter(|n| *n == plain_len).ok_or_else(|| bad("The PCD file's compressed size does not match its point count."))?;
            if packed_len > r.len()?.saturating_sub(r.position()) {
                return Err(bad("The PCD file ends before its compressed data."));
            }
            let mut packed_bytes = Vec::new();
            packed_bytes.try_reserve_exact(packed_len as usize).map_err(|_| bad("The PCD file is too large to decompress in memory."))?;
            packed_bytes.resize(packed_len as usize, 0);
            if r.read(&mut packed_bytes)? < packed_bytes.len() {
                return Err(bad("The PCD file ends before its compressed data."));
            }
            let plain = lzf::decompress(&packed_bytes, expected as usize)?;
            // In this layout each field is one block: all x, then all y, ...
            let mut block_at = 0usize;
            let mut starts = vec![0usize; names.len()];
            for &(i, bytes) in &widths {
                starts[i] = block_at;
                block_at += bytes * promised as usize;
            }
            let mut place = |slot: &mut Option<Slot>| {
                if let Some(s) = slot {
                    // Find the field this slot came from by its record offset.
                    let mut offset = 0;
                    for &(i, bytes) in &widths {
                        if offset == s.at {
                            s.block_at = starts[i];
                            break;
                        }
                        offset += bytes;
                    }
                }
            };
            slots.iter_mut().for_each(&mut place);
            place(&mut packed);
            Data::Columns(plain)
        }
        other => return Err(IoError::Unsupported(format!("PCD data stored as \"{other}\" is not supported."))),
    };

    let rows = PcdRows { r, data, data_at, slots, packed, promised, count: promised, next: 0, short: None, record: vec![0; stride], line: Vec::new() };
    Ok(Box::new(Rows::open(rows, Vec::new())?))
}

fn unpack(bits: u32, vals: &mut RowVals) {
    vals[R] = f64::from((bits >> 16) & 255);
    vals[R + 1] = f64::from((bits >> 8) & 255);
    vals[R + 2] = f64::from(bits & 255);
}

impl PcdRows {
    fn stop_short(&mut self) -> Row {
        self.short = Some((self.promised, self.next));
        self.count = self.next;
        Row::End
    }
}

impl RowReader for PcdRows {
    fn shape(&self) -> Shape {
        let has = |s: usize| self.slots[s].is_some();
        let float = |s: usize| self.slots[s].is_some_and(|slot| slot.ty.is_float());
        let separate = has(R) && has(R + 1) && has(R + 2);
        Shape {
            rgb: self.packed.is_some() || separate,
            intensity: has(INTENSITY),
            class: has(CLASS),
            rgb_float: self.packed.is_none() && float(R),
            intensity_float: float(INTENSITY),
            count: Some(self.promised),
        }
    }

    fn next_row(&mut self, vals: &mut RowVals) -> Result<Row, IoError> {
        if self.next >= self.count {
            return Ok(Row::End);
        }
        match &self.data {
            Data::Ascii => {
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
                for (index, token) in text.split_ascii_whitespace().enumerate() {
                    for (k, slot) in self.slots.iter().enumerate() {
                        if slot.is_some_and(|s| s.token == index) {
                            if let Ok(v) = token.parse::<f64>() {
                                vals[k] = v;
                                have |= 1 << k;
                            }
                        }
                    }
                    if let Some(p) = self.packed.filter(|p| p.token == index) {
                        // Float-typed colour is the bit pattern written as a float.
                        let bits = if p.ty.is_float() { token.parse::<f32>().map(f32::to_bits).ok() } else { token.parse::<f64>().ok().map(|v| v as u32) };
                        if let Some(bits) = bits {
                            unpack(bits, vals);
                        }
                    }
                }
                Ok(if have & 7 == 7 { Row::Point } else { Row::Skip })
            }
            Data::Binary => {
                if self.r.read(&mut self.record)? < self.record.len() {
                    return Ok(self.stop_short());
                }
                self.next += 1;
                for (k, slot) in self.slots.iter().enumerate() {
                    vals[k] = slot.map_or(0.0, |s| s.ty.get(&self.record, s.at, false));
                }
                if let Some(p) = self.packed {
                    unpack(u32::from_le_bytes(take(&self.record, p.at)), vals);
                }
                Ok(Row::Point)
            }
            Data::Columns(plain) => {
                let i = self.next as usize;
                self.next += 1;
                for (k, slot) in self.slots.iter().enumerate() {
                    vals[k] = slot.map_or(0.0, |s| s.ty.get(plain, s.block_at + i * s.block_step, false));
                }
                if let Some(p) = self.packed {
                    unpack(u32::from_le_bytes(take(plain, p.block_at + i * p.block_step)), vals);
                }
                Ok(Row::Point)
            }
        }
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        if !matches!(self.data, Data::Columns(_)) {
            self.r.seek(self.data_at)?;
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
