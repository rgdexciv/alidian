//! A file in this site's private storage (the origin private file system),
//! as something Rust can read, write and seek. The synchronous handle it
//! needs exists only in workers, so only the importer uses it.

use alidian_core::octree::Blob;
use std::io::{Error, Read, Result, Seek, SeekFrom, Write};
use wasm_bindgen::JsValue;
use web_sys::{FileSystemReadWriteOptions, FileSystemSyncAccessHandle};

pub struct OpfsFile {
    handle: FileSystemSyncAccessHandle,
    pos: u64,
}

fn refused(e: JsValue) -> Error {
    let said = String::from(js_sys::Error::from(e).message());
    let lower = said.to_lowercase();
    if lower.contains("space") || lower.contains("quota") {
        return Error::other("this browser gives Alidian too little storage to index the file in parts. A private window gives very little: open Alidian in a normal window, or free some disk space");
    }
    Error::other(format!("the browser's storage refused: {said}"))
}

impl OpfsFile {
    pub fn new(handle: FileSystemSyncAccessHandle) -> OpfsFile {
        OpfsFile { handle, pos: 0 }
    }

    fn here(&self) -> FileSystemReadWriteOptions {
        let options = FileSystemReadWriteOptions::new();
        options.set_at(self.pos as f64);
        options
    }
}

impl Read for OpfsFile {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let got = self.handle.read_with_u8_array_and_options(buf, &self.here()).map_err(refused)? as usize;
        self.pos += got as u64;
        Ok(got)
    }
}

impl Write for OpfsFile {
    fn write(&mut self, buf: &[u8]) -> Result<usize> {
        let put = self.handle.write_with_u8_array_and_options(buf, &self.here()).map_err(refused)? as usize;
        self.pos += put as u64;
        Ok(put)
    }

    fn flush(&mut self) -> Result<()> {
        self.handle.flush().map_err(refused)
    }
}

impl Seek for OpfsFile {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let to = match to {
            SeekFrom::Start(at) => i128::from(at),
            SeekFrom::End(by) => self.handle.get_size().map_err(refused)? as i128 + i128::from(by),
            SeekFrom::Current(by) => i128::from(self.pos) + i128::from(by),
        };
        self.pos = u64::try_from(to).map_err(|_| Error::other("a place before the start of the file"))?;
        Ok(self.pos)
    }
}

impl Blob for OpfsFile {
    fn set_len(&mut self, len: u64) -> Result<()> {
        self.handle.truncate_with_f64(len as f64).map_err(refused)
    }
}

impl Drop for OpfsFile {
    fn drop(&mut self) {
        // Writes are flushed by the store; closing lets other workers in.
        self.handle.close();
    }
}
