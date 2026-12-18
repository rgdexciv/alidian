//! LAS 1.0 to 1.4, point formats 0 to 10.

use super::{take, Buffered, IoError, PointSource, ReadSeek, SourceInfo, Vlr};
use crate::cloud::{Aabb, Attrs, Points};

/// Smallest legal record for each point format.
pub(crate) const MIN_RECORD: [usize; 11] = [20, 28, 26, 34, 57, 63, 30, 36, 38, 59, 67];
/// Where the three 16-bit colour values start, for formats that have them.
const RGB_AT: [Option<usize>; 11] = [None, None, Some(20), Some(28), None, Some(28), None, Some(30), Some(30), None, Some(30)];
/// Smallest header (LAS 1.0 to 1.2).
const HEADER_MIN: usize = 227;
const HEADER_MAX: usize = 375;
const SAMPLE_RECORDS: u64 = 2048;

#[derive(Clone, Debug)]
pub(crate) struct Header {
    pub format: u8,
    pub compressed: bool,
    pub record_len: usize,
    pub header_size: u64,
    pub vlr_count: u32,
    pub points_at: u64,
    /// Point count as the header states it; 0 when it does not say.
    pub count: u64,
    pub scale: [f64; 3],
    pub offset: [f64; 3],
    pub bounds: Option<Aabb>,
    /// Start of the extended records that may follow the points (LAS 1.4).
    pub evlr_at: u64,
    pub evlr_count: u32,
}

pub(crate) fn parse_header(b: &[u8]) -> Result<Header, IoError> {
    if b.len() < HEADER_MIN || !b.starts_with(b"LASF") {
        return Err(IoError::Format("This is not a LAS file.".into()));
    }
    let (major, minor) = (b[24], b[25]);
    if major != 1 {
        return Err(IoError::Unsupported(format!("LAS version {major}.{minor} is not supported.")));
    }
    let points_at = u64::from(u32::from_le_bytes(take(b, 96)));
    let raw_format = b[104];
    let format = raw_format & 0x3F;
    if format > 10 {
        return Err(IoError::Unsupported(format!("LAS point format {format} is not supported.")));
    }
    let record_len = usize::from(u16::from_le_bytes(take(b, 105)));
    if record_len < MIN_RECORD[usize::from(format)] {
        return Err(IoError::Format(format!("The LAS header gives point records of {record_len} bytes, too short for point format {format}.")));
    }
    if points_at < HEADER_MIN as u64 {
        return Err(IoError::Format("The LAS header places the points inside the header.".into()));
    }
    let f64_at = |at: usize| f64::from_le_bytes(take(b, at));
    let scale = [f64_at(131), f64_at(139), f64_at(147)];
    let offset = [f64_at(155), f64_at(163), f64_at(171)];
    if scale.iter().any(|s| !s.is_finite() || *s == 0.0) || offset.iter().any(|o| !o.is_finite()) {
        return Err(IoError::Format("The LAS header has an unusable scale or offset.".into()));
    }
    let bounds = Aabb { min: [f64_at(187), f64_at(203), f64_at(219)], max: [f64_at(179), f64_at(195), f64_at(211)] };
    let bounds = (bounds.is_finite() && !bounds.is_empty()).then_some(bounds);
    let legacy = u64::from(u32::from_le_bytes(take(b, 107)));
    let modern = if minor >= 4 { u64::from_le_bytes(take(b, 247)) } else { 0 };
    let evlr_at = if minor >= 4 { u64::from_le_bytes(take(b, 235)) } else { 0 };
    let evlr_count = if minor >= 4 { u32::from_le_bytes(take(b, 243)) } else { 0 };
    Ok(Header {
        format,
        compressed: raw_format & 0x80 != 0,
        record_len,
        header_size: u64::from(u16::from_le_bytes(take(b, 94))),
        vlr_count: u32::from_le_bytes(take(b, 100)),
        points_at,
        count: if modern != 0 { modern } else { legacy },
        scale,
        offset,
        bounds,
        evlr_at,
        evlr_count,
    })
}

/// Text from a fixed-width field: up to the first zero byte, trimmed.
fn field_text(b: &[u8]) -> String {
    String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).trim().to_string()
}

/// Read exactly `len` bytes at `at`, or `None` when the file ends first.
fn read_at(r: &mut Buffered, at: u64, len: usize) -> Result<Option<Vec<u8>>, IoError> {
    let mut out = vec![0u8; len];
    r.seek(at)?;
    Ok((r.read(&mut out)? == len).then_some(out))
}

/// The records that say which coordinate system the cloud is in, from the
/// records after the header and, in LAS 1.4, those after the points.
fn read_crs(r: &mut Buffered, h: &Header, file_len: u64) -> Result<Vec<Vlr>, IoError> {
    const CRS_USER: &str = "LASF_Projection";
    const MOST: u64 = 16 << 20;
    let mut out = Vec::new();
    let mut at = h.header_size;
    for _ in 0..h.vlr_count.min(10_000) {
        let Some(head) = read_at(r, at, 54)?.filter(|_| at + 54 <= h.points_at) else {
            break;
        };
        let len = u64::from(u16::from_le_bytes([head[20], head[21]]));
        if at + 54 + len > h.points_at {
            break;
        }
        if field_text(&head[2..18]) == CRS_USER {
            if let Some(data) = read_at(r, at + 54, len as usize)? {
                out.push(Vlr { user: CRS_USER.into(), record: u16::from_le_bytes([head[18], head[19]]), description: field_text(&head[22..54]), data });
            }
        }
        at += 54 + len;
    }
    let mut at = h.evlr_at;
    for _ in 0..if h.evlr_at > 0 { h.evlr_count.min(10_000) } else { 0 } {
        let Some(head) = read_at(r, at, 60)? else {
            break;
        };
        let len = u64::from_le_bytes(take(&head, 20));
        if at.saturating_add(60).saturating_add(len) > file_len {
            break;
        }
        if field_text(&head[2..18]) == CRS_USER && len <= MOST {
            if let Some(data) = read_at(r, at + 60, len as usize)? {
                out.push(Vlr { user: CRS_USER.into(), record: u16::from_le_bytes([head[18], head[19]]), description: field_text(&head[28..60]), data });
            }
        }
        at += 60 + len;
    }
    Ok(out)
}

/// Turns raw point records into columns.
#[derive(Clone, Debug)]
pub(crate) struct Decoder {
    scale: [f64; 3],
    offset: [f64; 3],
    /// Point formats 6 and up lay the flag bytes out differently.
    modern: bool,
    rgb_at: Option<usize>,
    /// 8 when colour uses the full 16 bits, 0 when a writer stored bytes.
    pub rgb_shift: u32,
}

impl Decoder {
    pub fn new(h: &Header) -> Decoder {
        Decoder { scale: h.scale, offset: h.offset, modern: h.format >= 6, rgb_at: RGB_AT[usize::from(h.format)], rgb_shift: 0 }
    }

    pub fn has_rgb(&self) -> bool {
        self.rgb_at.is_some()
    }

    pub fn world(&self, rec: &[u8]) -> [f64; 3] {
        [0, 1, 2].map(|a| f64::from(i32::from_le_bytes(take(rec, a * 4))) * self.scale[a] + self.offset[a])
    }

    /// True when any colour value in `rec` needs more than 8 bits.
    pub fn rgb_is_wide(&self, rec: &[u8]) -> bool {
        self.rgb_at.is_some_and(|at| (0..3).any(|k| u16::from_le_bytes(take(rec, at + k * 2)) > 255))
    }

    /// Append one record. False when its coordinates cannot be used.
    pub fn push(&self, rec: &[u8], origin: [f64; 3], index: u64, out: &mut Points) -> bool {
        let world = self.world(rec);
        let mut pos = [0f32; 3];
        for a in 0..3 {
            let v = (world[a] - origin[a]) as f32;
            if !v.is_finite() {
                return false;
            }
            pos[a] = v;
        }
        out.pos.push(pos);
        out.index.push(index.min(u64::from(u32::MAX)) as u32);
        out.intensity.push(u16::from_le_bytes(take(rec, 12)));
        let flags = take::<3>(rec, 14);
        if self.modern {
            out.ret.push(flags[0]);
            out.class.push(flags[2]);
        } else {
            out.ret.push((flags[0] & 7) | ((flags[0] >> 3) & 7) << 4);
            out.class.push(flags[1] & 31);
        }
        if let Some(at) = self.rgb_at {
            out.rgb.push([0, 1, 2].map(|k| (u16::from_le_bytes(take(rec, at + k * 2)) >> self.rgb_shift) as u8));
        }
        true
    }
}

/// Where the point records come from: straight off the file, or through
/// the LAZ decompressor.
enum Records {
    Raw(Buffered),
    #[cfg(feature = "laz")]
    Laz(super::laz::LazRecords),
}

impl Records {
    /// Fill `out`, a whole number of records, as far as the file allows.
    /// Returns the records read.
    fn read(&mut self, out: &mut [u8], record_len: usize) -> Result<usize, IoError> {
        match self {
            Records::Raw(r) => Ok(r.read(out)? / record_len),
            #[cfg(feature = "laz")]
            Records::Laz(z) => Ok(z.read(out, record_len)),
        }
    }

    fn rewind(&mut self, points_at: u64) -> Result<(), IoError> {
        match self {
            Records::Raw(r) => r.seek(points_at),
            #[cfg(feature = "laz")]
            Records::Laz(z) => z.rewind(),
        }
    }
}

pub(crate) struct LasSource {
    records: Records,
    points_at: u64,
    record_len: usize,
    decoder: Decoder,
    total: u64,
    next: u64,
    bad: u64,
    info: SourceInfo,
    scratch: Vec<u8>,
}

pub fn open(reader: Box<dyn ReadSeek>) -> Result<Box<dyn PointSource>, IoError> {
    let mut r = Buffered::new(reader)?;
    let mut head = vec![0u8; HEADER_MAX];
    let got = r.read(&mut head)?;
    head.truncate(got);
    let h = parse_header(&head)?;
    let file_len = r.len()?;
    let crs = read_crs(&mut r, &h, file_len)?;
    r.seek(got as u64)?;
    let mut decoder = Decoder::new(&h);
    let mut scratch = vec![0u8; h.record_len];
    // The origin comes from the points themselves: header bounds are often
    // stale, zero, or stretched by one stray point.
    let mut anchor = None;
    let mut warnings = Vec::new();

    let (records, total) = if h.compressed {
        open_compressed(r, &h, &mut decoder, &mut anchor, &mut scratch)?
    } else {
        let file_len = r.len()?;
        let data_end = if h.evlr_at > h.points_at && h.evlr_at <= file_len { h.evlr_at } else { file_len };
        let held = data_end.saturating_sub(h.points_at) / h.record_len as u64;
        let total = if h.count == 0 {
            held
        } else {
            if h.count > held {
                warnings.push(format!("The header promises {} points but the file holds {held}.", h.count));
            }
            h.count.min(held)
        };
        // Look at records from the start, middle and end: to find a first
        // point when the header has no bounds, and to tell 16-bit colour
        // from bytes.
        let starts = [0, total / 2, total.saturating_sub(SAMPLE_RECORDS)];
        'sample: for (k, start) in starts.into_iter().enumerate() {
            if !decoder.has_rgb() && (anchor.is_some() || k > 0) {
                break;
            }
            r.seek(h.points_at + start * h.record_len as u64)?;
            for _ in 0..SAMPLE_RECORDS.min(total - start) {
                if r.read(&mut scratch)? < scratch.len() {
                    break;
                }
                anchor.get_or_insert_with(|| decoder.world(&scratch));
                if decoder.rgb_is_wide(&scratch) {
                    decoder.rgb_shift = 8;
                    break 'sample;
                }
            }
        }
        r.seek(h.points_at)?;
        (Records::Raw(r), total)
    };

    let mut attrs = Attrs::INTENSITY | Attrs::CLASS | Attrs::RETURNS;
    if decoder.has_rgb() {
        attrs.insert(Attrs::RGB);
    }
    let mut bounds = h.bounds;
    if let (Some(b), Some(a)) = (bounds, anchor) {
        let holds = (0..3).all(|k| {
            let slack = (b.max[k] - b.min[k]).abs() * 0.01 + 1.0;
            a[k] >= b.min[k] - slack && a[k] <= b.max[k] + slack
        });
        if !holds {
            warnings.push("The header's bounds do not hold the points, so they were ignored.".into());
            bounds = None;
        }
    }
    let info = SourceInfo { count: Some(total), bounds, attrs, anchor: anchor.unwrap_or([0.0; 3]), warnings, crs, layout: None };
    Ok(Box::new(LasSource { records, points_at: h.points_at, record_len: h.record_len, decoder, total, next: 0, bad: 0, info, scratch }))
}

#[cfg(not(feature = "laz"))]
fn open_compressed(_: Buffered, _: &Header, _: &mut Decoder, _: &mut Option<[f64; 3]>, _: &mut [u8]) -> Result<(Records, u64), IoError> {
    Err(IoError::Unsupported("Compressed LAS (LAZ) files cannot be opened in this build. Convert the file to LAS first.".into()))
}

#[cfg(feature = "laz")]
fn open_compressed(r: Buffered, h: &Header, decoder: &mut Decoder, anchor: &mut Option<[f64; 3]>, scratch: &mut [u8]) -> Result<(Records, u64), IoError> {
    if h.count == 0 {
        return Err(IoError::Format("This compressed LAS file does not say how many points it holds.".into()));
    }
    let mut laz = super::laz::LazRecords::open(r, h)?;
    // Compressed points only come out in order, so sample the first ones.
    for _ in 0..SAMPLE_RECORDS.min(h.count) {
        if laz.read(scratch, h.record_len) == 0 {
            break;
        }
        anchor.get_or_insert_with(|| decoder.world(scratch));
        if decoder.rgb_is_wide(scratch) {
            decoder.rgb_shift = 8;
            break;
        }
        if !decoder.has_rgb() {
            break;
        }
    }
    laz.rewind()?;
    Ok((Records::Laz(laz), h.count))
}

impl PointSource for LasSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError> {
        let mut appended = 0;
        while appended < max && self.next < self.total {
            let want = (self.total - self.next).min((max - appended) as u64) as usize;
            self.scratch.resize(want * self.record_len, 0);
            let got = self.records.read(&mut self.scratch, self.record_len)?.min(want);
            for (i, rec) in self.scratch.chunks_exact(self.record_len).take(got).enumerate() {
                if self.decoder.push(rec, origin, self.next + i as u64, out) {
                    appended += 1;
                } else {
                    self.bad += 1;
                }
            }
            self.next += got as u64;
            if got < want {
                // The file ends, or is damaged, before the promised count.
                self.info.warnings.push(format!("The header promises {} points but the file holds {}.", self.total, self.next));
                self.total = self.next;
                self.info.count = Some(self.total);
            }
        }
        if self.next >= self.total && self.bad > 0 {
            let what = super::plural(self.bad, "point was skipped: its", "points were skipped: their");
            self.info.warnings.push(format!("{what} coordinates are out of range."));
            self.bad = 0;
        }
        Ok(appended)
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.next = 0;
        self.bad = 0;
        self.records.rewind(self.points_at)
    }
}
