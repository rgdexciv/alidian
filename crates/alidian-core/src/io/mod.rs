//! Point-cloud file readers.
//!
//! Everything here reads files that came from somewhere else, so nothing may
//! panic on what it finds: a broken file is an `IoError` or a warning.

#[cfg(feature = "e57")]
mod e57;
pub mod kitti;
pub mod las;
pub mod nuscenes;
#[cfg(feature = "laz")]
mod laz;
mod lzf;
mod mem;
pub mod pcd;
pub mod ply;
mod rows;
pub mod xyz;

use crate::cloud::{Aabb, Attrs, Points};
use std::fmt;
use std::io::{Read, Seek, SeekFrom};

pub use mem::MemSource;
pub use xyz::XyzColumns;

pub trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

#[derive(Clone, Debug, PartialEq)]
pub enum IoError {
    /// The storage failed.
    Io(String),
    /// The file is not what it claims to be, or is damaged.
    Format(String),
    /// The file is fine but this build cannot read it.
    Unsupported(String),
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IoError::Io(m) | IoError::Format(m) | IoError::Unsupported(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for IoError {}

impl From<std::io::Error> for IoError {
    fn from(e: std::io::Error) -> IoError {
        IoError::Io(format!("The file could not be read: {e}."))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Las,
    Laz,
    Ply,
    Pcd,
    Xyz,
    E57,
}

impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Format::Las => "LAS",
            Format::Laz => "LAZ",
            Format::Ply => "PLY",
            Format::Pcd => "PCD",
            Format::Xyz => "XYZ text",
            Format::E57 => "E57",
        }
    }
}

/// Work out the format from the first bytes of a file, falling back on its name.
pub fn sniff(head: &[u8], name: &str) -> Option<Format> {
    if head.starts_with(b"LASF") {
        let compressed = head.get(104).is_some_and(|id| id & 0x80 != 0);
        return Some(if compressed { Format::Laz } else { Format::Las });
    }
    if head.starts_with(b"ply\n") || head.starts_with(b"ply\r") {
        return Some(Format::Ply);
    }
    if head.starts_with(b"# .PCD") || head.starts_with(b"VERSION ") {
        return Some(Format::Pcd);
    }
    if head.starts_with(b"ASTM-E57") {
        return Some(Format::E57);
    }
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    match ext.as_str() {
        "las" => Some(Format::Las),
        "laz" => Some(Format::Laz),
        "ply" => Some(Format::Ply),
        "pcd" => Some(Format::Pcd),
        "e57" => Some(Format::E57),
        "xyz" | "txt" | "csv" | "pts" | "asc" | "xyzrgb" | "xyzi" => Some(Format::Xyz),
        _ => None,
    }
}

/// A variable-length record of a LAS file, kept when it says which
/// coordinate system the cloud is in (user "LASF_Projection").
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Vlr {
    pub user: String,
    pub record: u16,
    pub description: String,
    pub data: Vec<u8>,
}

/// How a text file's columns were read: a name for each (from its header,
/// or "Column 1" ...), the first row's values, and what each column was taken
/// to hold ("x", "y", "z", "intensity", "red", "green", "blue", "class" or
/// "skip").
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextLayout {
    pub names: Vec<String>,
    pub sample: Vec<String>,
    pub roles: Vec<String>,
}

/// What a column of a text file can hold.
pub const COLUMN_ROLES: [&str; 9] = ["x", "y", "z", "intensity", "red", "green", "blue", "class", "skip"];

/// What a source knows about itself. `warnings` can grow while reading.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SourceInfo {
    /// Points in the file, when the file says.
    pub count: Option<u64>,
    /// Bounds in world coordinates, when the header carries them.
    pub bounds: Option<Aabb>,
    pub attrs: Attrs,
    /// A world coordinate inside the cloud, to choose a scene origin from.
    pub anchor: [f64; 3],
    pub warnings: Vec<String>,
    /// The records that say which coordinate system the cloud is in.
    pub crs: Vec<Vlr>,
    /// How a text file's columns were read; `None` for other files.
    pub layout: Option<TextLayout>,
}

pub trait PointSource {
    fn info(&self) -> &SourceInfo;

    /// Append up to `max` points to `out`, with positions made relative to
    /// `origin`. Returns how many were appended; 0 means the end.
    fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError>;

    /// Start again from the first point.
    fn rewind(&mut self) -> Result<(), IoError>;
}

#[derive(Clone, Debug, Default)]
pub struct OpenOpts {
    /// Column layout for text files; worked out from the file when `None`.
    pub xyz_columns: Option<XyzColumns>,
}

pub fn open(reader: Box<dyn ReadSeek>, format: Format, opts: &OpenOpts) -> Result<Box<dyn PointSource>, IoError> {
    match format {
        Format::Las | Format::Laz => las::open(reader),
        Format::Ply => ply::open(reader),
        Format::Pcd => pcd::open(reader),
        Format::Xyz => xyz::open(reader, opts.xyz_columns.clone()),
        #[cfg(feature = "e57")]
        Format::E57 => e57::open(reader),
        #[cfg(not(feature = "e57"))]
        Format::E57 => Err(IoError::Unsupported("E57 files cannot be opened in this build. Convert the file to LAS first.".into())),
    }
}

// --- shared helpers ----------------------------------------------------------

/// `N` bytes at `at`, or zeros when the slice is too short.
pub fn take<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    let mut out = [0u8; N];
    if let Some(src) = at.checked_add(N).and_then(|end| b.get(at..end)) {
        out.copy_from_slice(src);
    }
    out
}

pub(crate) fn plural(n: u64, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// A number type as files store it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Num {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
}

impl Num {
    pub fn size(self) -> usize {
        match self {
            Num::I8 | Num::U8 => 1,
            Num::I16 | Num::U16 => 2,
            Num::I32 | Num::U32 | Num::F32 => 4,
            Num::I64 | Num::U64 | Num::F64 => 8,
        }
    }

    pub fn is_float(self) -> bool {
        matches!(self, Num::F32 | Num::F64)
    }

    /// Read one value at `at`. Out-of-range reads give zero.
    pub fn get(self, b: &[u8], at: usize, big: bool) -> f64 {
        macro_rules! read {
            ($t:ty, $n:literal) => {{
                let raw = take::<$n>(b, at);
                (if big { <$t>::from_be_bytes(raw) } else { <$t>::from_le_bytes(raw) }) as f64
            }};
        }
        match self {
            Num::I8 => read!(i8, 1),
            Num::U8 => read!(u8, 1),
            Num::I16 => read!(i16, 2),
            Num::U16 => read!(u16, 2),
            Num::I32 => read!(i32, 4),
            Num::U32 => read!(u32, 4),
            Num::I64 => read!(i64, 8),
            Num::U64 => read!(u64, 8),
            Num::F32 => read!(f32, 4),
            Num::F64 => read!(f64, 8),
        }
    }
}

const CHUNK: usize = 1 << 20;
const MAX_LINE: usize = 1 << 16;

/// A buffered reader that can hand out both lines and raw bytes, and knows
/// where it is.
pub(crate) struct Buffered {
    inner: Box<dyn ReadSeek>,
    buf: Vec<u8>,
    start: usize,
    end: usize,
    /// Stream position of `buf[start]`.
    pos: u64,
}

impl Buffered {
    pub fn new(mut inner: Box<dyn ReadSeek>) -> Result<Buffered, IoError> {
        inner.seek(SeekFrom::Start(0))?;
        Ok(Buffered { inner, buf: vec![0; CHUNK], start: 0, end: 0, pos: 0 })
    }

    fn fill(&mut self) -> Result<bool, IoError> {
        self.start = 0;
        self.end = 0;
        loop {
            match self.inner.read(&mut self.buf) {
                Ok(0) => return Ok(false),
                Ok(n) => {
                    self.end = n.min(self.buf.len());
                    return Ok(true);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }

    pub fn position(&self) -> u64 {
        self.pos
    }

    pub fn seek(&mut self, pos: u64) -> Result<(), IoError> {
        let buf_start = self.pos - self.start as u64;
        let buf_end = buf_start + self.end as u64;
        if pos >= buf_start && pos <= buf_end {
            self.start = (pos - buf_start) as usize;
        } else {
            self.inner.seek(SeekFrom::Start(pos))?;
            self.start = 0;
            self.end = 0;
        }
        self.pos = pos;
        Ok(())
    }

    /// Give the underlying reader back. Its position is not defined.
    pub fn into_inner(self) -> Box<dyn ReadSeek> {
        self.inner
    }

    /// Length of the whole stream.
    pub fn len(&mut self) -> Result<u64, IoError> {
        let inner_pos = self.pos - self.start as u64 + self.end as u64;
        let len = self.inner.seek(SeekFrom::End(0))?;
        self.inner.seek(SeekFrom::Start(inner_pos))?;
        Ok(len)
    }

    /// Fill `out` as far as the stream allows; returns the bytes read.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, IoError> {
        let mut done = 0;
        while done < out.len() {
            if self.start == self.end {
                if out.len() - done >= CHUNK {
                    // A large read goes straight to the source.
                    self.start = 0;
                    self.end = 0;
                    match self.inner.read(&mut out[done..]) {
                        Ok(0) => break,
                        Ok(n) => {
                            done += n;
                            self.pos += n as u64;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(e) => return Err(e.into()),
                    }
                    continue;
                }
                if !self.fill()? {
                    break;
                }
            }
            let n = (self.end - self.start).min(out.len() - done);
            out[done..done + n].copy_from_slice(&self.buf[self.start..self.start + n]);
            self.start += n;
            self.pos += n as u64;
            done += n;
        }
        Ok(done)
    }

    /// The next line without its line ending. `false` at the end of the
    /// stream. A line longer than 64 KB is cut short.
    pub fn line(&mut self, out: &mut Vec<u8>) -> Result<bool, IoError> {
        out.clear();
        let mut any = false;
        loop {
            if self.start == self.end && !self.fill()? {
                break;
            }
            any = true;
            let window = &self.buf[self.start..self.end];
            let newline = window.iter().position(|&b| b == b'\n');
            let take = newline.unwrap_or(window.len());
            let room = MAX_LINE.saturating_sub(out.len());
            out.extend_from_slice(&window[..take.min(room)]);
            let used = take + usize::from(newline.is_some());
            self.start += used;
            self.pos += used as u64;
            if newline.is_some() {
                break;
            }
        }
        if out.last() == Some(&b'\r') {
            out.pop();
        }
        Ok(any)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn buffered(data: &[u8]) -> Buffered {
        Buffered::new(Box::new(Cursor::new(data.to_vec()))).unwrap()
    }

    #[test]
    fn lines_with_every_ending() {
        let mut r = buffered(b"one\ntwo\r\n\nlast");
        let mut line = Vec::new();
        let mut seen = Vec::new();
        while r.line(&mut line).unwrap() {
            seen.push(String::from_utf8(line.clone()).unwrap());
        }
        assert_eq!(seen, ["one", "two", "", "last"]);
        assert_eq!(r.position(), 14);
    }

    #[test]
    fn bytes_after_lines_and_seeking_back() {
        let mut r = buffered(b"head\n\x01\x02\x03\x04tail");
        let mut line = Vec::new();
        assert!(r.line(&mut line).unwrap());
        assert_eq!(r.position(), 5);
        let mut four = [0u8; 4];
        assert_eq!(r.read(&mut four).unwrap(), 4);
        assert_eq!(four, [1, 2, 3, 4]);
        let mut rest = [0u8; 10];
        assert_eq!(r.read(&mut rest).unwrap(), 4, "a short read at the end is not an error");
        r.seek(5).unwrap();
        assert_eq!(r.read(&mut four).unwrap(), 4);
        assert_eq!(four, [1, 2, 3, 4]);
        assert_eq!(r.len().unwrap(), 13);
    }

    #[test]
    fn a_read_larger_than_the_buffer() {
        let data: Vec<u8> = (0..3 * CHUNK + 17).map(|i| (i % 251) as u8).collect();
        let mut r = buffered(&data);
        let mut small = [0u8; 5];
        r.read(&mut small).unwrap();
        let mut big = vec![0u8; 2 * CHUNK + 100];
        assert_eq!(r.read(&mut big).unwrap(), big.len());
        assert_eq!(big[..], data[5..5 + big.len()]);
        assert_eq!(r.position(), 5 + big.len() as u64);
        r.seek(3).unwrap();
        r.read(&mut small).unwrap();
        assert_eq!(small[..], data[3..8]);
    }

    #[test]
    fn a_line_with_no_end_is_cut_not_swallowed_whole() {
        let data = vec![b'7'; MAX_LINE * 3];
        let mut r = buffered(&data);
        let mut line = Vec::new();
        assert!(r.line(&mut line).unwrap());
        assert_eq!(line.len(), MAX_LINE);
        assert!(!r.line(&mut line).unwrap());
    }

    #[test]
    fn take_is_zero_past_the_end() {
        assert_eq!(take::<4>(&[1, 2, 3], 0), [0; 4]);
        assert_eq!(take::<2>(&[1, 2, 3], 1), [2, 3]);
        assert_eq!(take::<2>(&[1, 2, 3], usize::MAX), [0; 2]);
    }

    #[test]
    fn numbers_in_both_byte_orders() {
        assert_eq!(Num::U16.get(&[1, 2], 0, false), 513.0);
        assert_eq!(Num::U16.get(&[1, 2], 0, true), 258.0);
        assert_eq!(Num::I8.get(&[0xFF], 0, false), -1.0);
        assert_eq!(Num::F32.get(&1.5f32.to_be_bytes(), 0, true), 1.5);
        assert_eq!(Num::F64.get(&[0; 4], 0, false), 0.0, "a short slice reads as zero");
    }
}
