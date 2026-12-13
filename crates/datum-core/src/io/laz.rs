//! Compressed LAS (LAZ), decompressed by the `laz` crate into the same point
//! records the LAS reader decodes.

use super::las::Header;
use super::{take, Buffered, IoError, ReadSeek};
use laz::{LasZipDecompressor, LazVlr};
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::marker::PhantomData;

/// Size of a variable-length record's own header.
const VLR_HEADER: u64 = 54;

/// `laz` asks for a source that may be shared between threads, because one of
/// its optional modes is threaded. That mode is not compiled in here, and
/// `LazRecords` below cannot leave the thread that made it, so the source is
/// only ever touched from one thread.
struct Local(BufReader<Box<dyn ReadSeek>>);

// SAFETY: see the type's note; `LazRecords` is neither `Send` nor `Sync`.
unsafe impl Send for Local {}
unsafe impl Sync for Local {}

impl Read for Local {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for Local {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

fn laz_error(e: laz::LasZipError) -> IoError {
    IoError::Format(format!("The compressed LAS data could not be read: {e}."))
}

pub(crate) struct LazRecords {
    /// `None` only if rebuilding it failed.
    inner: Option<LasZipDecompressor<'static, Local>>,
    vlr: LazVlr,
    points_at: u64,
    /// Keeps this type on the thread that made it; see `Local`.
    _here: PhantomData<*const ()>,
}

impl LazRecords {
    pub fn open(mut r: Buffered, h: &Header) -> Result<LazRecords, IoError> {
        // The compression is described by one of the records between the
        // header and the points.
        let mut at = h.header_size;
        let mut found = None;
        for _ in 0..h.vlr_count.min(4096) {
            if at + VLR_HEADER > h.points_at {
                break;
            }
            r.seek(at)?;
            let mut head = [0u8; VLR_HEADER as usize];
            if r.read(&mut head)? < head.len() {
                break;
            }
            let len = u64::from(u16::from_le_bytes(take(&head, 20)));
            let id = u16::from_le_bytes(take(&head, 18));
            if id == LazVlr::RECORD_ID && head[2..18].starts_with(LazVlr::USER_ID.as_bytes()) {
                let mut data = vec![0u8; len as usize];
                if r.read(&mut data)? == data.len() {
                    found = Some(LazVlr::from_buffer(&data).map_err(laz_error)?);
                }
                break;
            }
            at += VLR_HEADER + len;
        }
        let vlr = found.ok_or_else(|| IoError::Format("This compressed LAS file is missing the record that describes its compression.".into()))?;
        if vlr.items_size() != h.record_len as u64 {
            return Err(IoError::Format("The compressed LAS file's point layout does not match its header.".into()));
        }
        let mut source = Local(BufReader::with_capacity(1 << 20, r.into_inner()));
        source.seek(SeekFrom::Start(h.points_at))?;
        let inner = LasZipDecompressor::new(source, vlr.clone()).map_err(laz_error)?;
        Ok(LazRecords { inner: Some(inner), vlr, points_at: h.points_at, _here: PhantomData })
    }

    /// Decompress into `out`, a whole number of records. Returns the records
    /// that came out before the data ended or turned out damaged.
    pub fn read(&mut self, out: &mut [u8], record_len: usize) -> usize {
        let Some(inner) = self.inner.as_mut() else {
            return 0;
        };
        let mut done = 0;
        for record in out.chunks_exact_mut(record_len.max(1)) {
            if inner.decompress_one(record).is_err() {
                break;
            }
            done += 1;
        }
        done
    }

    /// Start again from the first point. Rebuilding the decompressor works
    /// for every file; seeking inside it needs a chunk table some files lack.
    pub fn rewind(&mut self) -> Result<(), IoError> {
        let inner = self.inner.take().ok_or_else(|| IoError::Format("The compressed LAS data can no longer be read.".into()))?;
        let mut source = inner.into_inner();
        source.seek(SeekFrom::Start(self.points_at))?;
        self.inner = Some(LasZipDecompressor::new(source, self.vlr.clone()).map_err(laz_error)?);
        Ok(())
    }
}
