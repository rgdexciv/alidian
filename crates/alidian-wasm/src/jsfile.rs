//! A browser `File` as something Rust can read and seek. It reads through
//! `FileReaderSync`, which only exists inside a worker, so this type is only
//! used by the importer.

use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use web_sys::{File, FileReaderSync};

/// Bytes fetched from the file at a time.
const WINDOW: usize = 4 << 20;

pub struct JsFile {
    file: File,
    reader: FileReaderSync,
    len: u64,
    pos: u64,
    window: Vec<u8>,
    /// File offset of `window[0]`.
    window_at: u64,
}

fn gone() -> Error {
    Error::new(ErrorKind::Other, "the browser could not read it; it may have been moved, changed or deleted")
}

impl JsFile {
    pub fn new(file: File) -> Result<JsFile> {
        let reader = FileReaderSync::new().map_err(|_| Error::new(ErrorKind::Unsupported, "files can only be read from a worker"))?;
        let len = file.size().max(0.0) as u64;
        Ok(JsFile { file, reader, len, pos: 0, window: Vec::new(), window_at: 0 })
    }

    /// Read exactly `out.len()` bytes starting at `start`.
    fn fetch(&self, start: u64, out: &mut [u8]) -> Result<()> {
        let end = start + out.len() as u64;
        let blob = self.file.slice_with_f64_and_f64(start as f64, end as f64).map_err(|_| gone())?;
        let buffer = self.reader.read_as_array_buffer(&blob).map_err(|_| gone())?;
        let bytes = js_sys::Uint8Array::new(&buffer);
        if bytes.length() as usize != out.len() {
            return Err(gone());
        }
        bytes.copy_to(out);
        Ok(())
    }
}

impl Read for JsFile {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        if out.is_empty() || self.pos >= self.len {
            return Ok(0);
        }
        let left = self.len - self.pos;
        let in_window = self.pos >= self.window_at && self.pos < self.window_at + self.window.len() as u64;
        if !in_window {
            if out.len() >= WINDOW {
                // A large read goes straight into the caller's buffer.
                let n = (out.len() as u64).min(left).min(64 << 20) as usize;
                self.fetch(self.pos, &mut out[..n])?;
                self.pos += n as u64;
                return Ok(n);
            }
            let n = (WINDOW as u64).min(left) as usize;
            let mut window = std::mem::take(&mut self.window);
            window.resize(n, 0);
            let fetched = self.fetch(self.pos, &mut window);
            self.window = window;
            if let Err(e) = fetched {
                self.window.clear();
                return Err(e);
            }
            self.window_at = self.pos;
        }
        let from = (self.pos - self.window_at) as usize;
        let n = out.len().min(self.window.len() - from);
        out[..n].copy_from_slice(&self.window[from..from + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for JsFile {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
        };
        self.pos = target.ok_or_else(|| Error::new(ErrorKind::InvalidInput, "seek before the start of the file"))?;
        Ok(self.pos)
    }
}
