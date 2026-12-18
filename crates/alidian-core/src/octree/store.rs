//! Where a large build keeps what does not fit in memory: the points sorted
//! into buckets while indexing, and the points of every node once built.

use crate::io::IoError;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};

/// Named byte strings. A key written with `append` grows; `get` returns all
/// its bytes in the order they were written.
pub trait ChunkStore {
    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError>;
    fn append(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError>;
    fn get(&self, key: &str) -> Result<Vec<u8>, IoError>;
    fn remove(&mut self, key: &str) -> Result<(), IoError>;
}

fn missing(key: &str) -> IoError {
    IoError::Io(format!("The working file has no part \"{key}\"."))
}

/// A store held in memory, for tests and small jobs.
#[derive(Default)]
pub struct MemStore {
    files: HashMap<String, Vec<u8>>,
}

impl MemStore {
    pub fn new() -> MemStore {
        MemStore::default()
    }

    /// How many keys are kept.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Every key, in no order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }
}

impl ChunkStore for MemStore {
    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.files.insert(key.to_string(), bytes.to_vec());
        Ok(())
    }

    fn append(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.files.entry(key.to_string()).or_default().extend_from_slice(bytes);
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Vec<u8>, IoError> {
        self.files.get(key).cloned().ok_or_else(|| missing(key))
    }

    fn remove(&mut self, key: &str) -> Result<(), IoError> {
        self.files.remove(key);
        Ok(())
    }
}

/// A file that can be read, written, moved about in and cut short.
pub trait Blob: Read + Write + Seek {
    fn set_len(&mut self, len: u64) -> std::io::Result<()>;
}

impl Blob for std::io::Cursor<Vec<u8>> {
    fn set_len(&mut self, len: u64) -> std::io::Result<()> {
        let len = usize::try_from(len).map_err(|_| std::io::Error::other("too long"))?;
        self.get_mut().resize(len, 0);
        Ok(())
    }
}

const MAGIC: &[u8; 8] = b"ALIDIAN1";
/// The last bytes of a sealed store: magic, where its index starts, how long it is.
const FOOTER: u64 = 24;

/// Where the bytes of one write went.
#[derive(Clone, Copy, Debug)]
struct Piece {
    at: u64,
    len: u32,
}

/// A store kept in one file. Bytes are only ever added at the end; `seal`
/// writes an index after them so the store can be opened again, which is
/// how a scan that was indexed once opens at once the next time.
pub struct LogStore<B: Blob> {
    blob: RefCell<B>,
    end: u64,
    index: HashMap<String, Vec<Piece>>,
}

fn io_failed(e: std::io::Error) -> IoError {
    IoError::Io(format!("The working file could not be used: {e}."))
}

impl<B: Blob> LogStore<B> {
    /// An empty store in `blob`, whatever it held before.
    pub fn create(mut blob: B) -> Result<LogStore<B>, IoError> {
        blob.set_len(0).map_err(io_failed)?;
        Ok(LogStore { blob: RefCell::new(blob), end: 0, index: HashMap::new() })
    }

    /// The sealed store in `blob`, or `None` when it holds none: never
    /// finished, cut short, or something else entirely.
    pub fn open(mut blob: B) -> Result<Option<LogStore<B>>, IoError> {
        Ok(Self::sealed(&mut blob)?.map(|(index, end)| LogStore { blob: RefCell::new(blob), end, index }))
    }

    /// The sealed store in `blob` and `true` when there is one; otherwise a
    /// new, empty store and `false`.
    pub fn open_or_create(mut blob: B) -> Result<(LogStore<B>, bool), IoError> {
        match Self::sealed(&mut blob)? {
            Some((index, end)) => Ok((LogStore { blob: RefCell::new(blob), end, index }, true)),
            None => Ok((Self::create(blob)?, false)),
        }
    }

    /// The index of a sealed store and where its bytes end, if `blob` holds one.
    fn sealed(blob: &mut B) -> Result<Option<(HashMap<String, Vec<Piece>>, u64)>, IoError> {
        let len = blob.seek(SeekFrom::End(0)).map_err(io_failed)?;
        if len < FOOTER {
            return Ok(None);
        }
        let mut footer = [0u8; FOOTER as usize];
        blob.seek(SeekFrom::Start(len - FOOTER)).map_err(io_failed)?;
        blob.read_exact(&mut footer).map_err(io_failed)?;
        if &footer[..8] != MAGIC {
            return Ok(None);
        }
        let word = |at: usize| u64::from_le_bytes(footer[at..at + 8].try_into().unwrap_or([0; 8]));
        let (at, size) = (word(8), word(16));
        if at.checked_add(size) != Some(len - FOOTER) || size > 256 << 20 {
            return Ok(None);
        }
        let mut raw = vec![0u8; size as usize];
        blob.seek(SeekFrom::Start(at)).map_err(io_failed)?;
        blob.read_exact(&mut raw).map_err(io_failed)?;
        Ok(parse_index(&raw, at).map(|index| (index, len)))
    }

    /// Write the index, so `open` finds everything again.
    pub fn seal(&mut self) -> Result<(), IoError> {
        let mut raw = Vec::new();
        raw.extend_from_slice(&(self.index.len() as u32).to_le_bytes());
        let mut keys: Vec<&String> = self.index.keys().collect();
        keys.sort();
        for key in keys {
            let pieces = &self.index[key];
            raw.extend_from_slice(&(key.len() as u16).to_le_bytes());
            raw.extend_from_slice(key.as_bytes());
            raw.extend_from_slice(&(pieces.len() as u32).to_le_bytes());
            for piece in pieces {
                raw.extend_from_slice(&piece.at.to_le_bytes());
                raw.extend_from_slice(&piece.len.to_le_bytes());
            }
        }
        let at = self.end;
        let mut footer = Vec::with_capacity(FOOTER as usize);
        footer.extend_from_slice(MAGIC);
        footer.extend_from_slice(&at.to_le_bytes());
        footer.extend_from_slice(&(raw.len() as u64).to_le_bytes());
        self.write_at_end(&raw)?;
        self.write_at_end(&footer)?;
        self.blob.get_mut().flush().map_err(io_failed)
    }

    /// Every key, in no order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.index.keys().map(String::as_str)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    pub fn into_inner(self) -> B {
        self.blob.into_inner()
    }

    fn write_at_end(&mut self, bytes: &[u8]) -> Result<Piece, IoError> {
        let len = u32::try_from(bytes.len()).map_err(|_| IoError::Io("One part of the working file is too large.".into()))?;
        let blob = self.blob.get_mut();
        blob.seek(SeekFrom::Start(self.end)).map_err(io_failed)?;
        blob.write_all(bytes).map_err(io_failed)?;
        let piece = Piece { at: self.end, len };
        self.end += u64::from(len);
        Ok(piece)
    }
}

fn parse_index(raw: &[u8], limit: u64) -> Option<HashMap<String, Vec<Piece>>> {
    let mut at = 0usize;
    let mut take = |n: usize| -> Option<&[u8]> {
        let part = raw.get(at..at.checked_add(n)?)?;
        at += n;
        Some(part)
    };
    let count = u32::from_le_bytes(take(4)?.try_into().ok()?);
    let mut index = HashMap::new();
    for _ in 0..count {
        let key_len = u16::from_le_bytes(take(2)?.try_into().ok()?) as usize;
        let key = String::from_utf8(take(key_len)?.to_vec()).ok()?;
        let n = u32::from_le_bytes(take(4)?.try_into().ok()?) as usize;
        let mut pieces = Vec::with_capacity(n.min(1 << 16));
        for _ in 0..n {
            let piece_at = u64::from_le_bytes(take(8)?.try_into().ok()?);
            let len = u32::from_le_bytes(take(4)?.try_into().ok()?);
            if piece_at.checked_add(u64::from(len))? > limit {
                return None;
            }
            pieces.push(Piece { at: piece_at, len });
        }
        index.insert(key, pieces);
    }
    Some(index)
}

impl<B: Blob> ChunkStore for LogStore<B> {
    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError> {
        let piece = self.write_at_end(bytes)?;
        self.index.insert(key.to_string(), vec![piece]);
        Ok(())
    }

    fn append(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError> {
        let piece = self.write_at_end(bytes)?;
        self.index.entry(key.to_string()).or_default().push(piece);
        Ok(())
    }

    fn get(&self, key: &str) -> Result<Vec<u8>, IoError> {
        let pieces = self.index.get(key).ok_or_else(|| missing(key))?;
        // A part cannot be longer than the whole file: pieces adding up to
        // more mean a damaged index, not a reason to run out of memory.
        let total = pieces.iter().try_fold(0u64, |sum, p| sum.checked_add(u64::from(p.len))).filter(|t| *t <= self.end).and_then(|t| usize::try_from(t).ok());
        let total = total.ok_or_else(|| IoError::Io(format!("The kept index is damaged: part \"{key}\" is longer than the file.")))?;
        let mut out = vec![0u8; total];
        let mut blob = self.blob.borrow_mut();
        let mut filled = 0;
        for piece in pieces {
            blob.seek(SeekFrom::Start(piece.at)).map_err(io_failed)?;
            blob.read_exact(&mut out[filled..filled + piece.len as usize]).map_err(io_failed)?;
            filled += piece.len as usize;
        }
        Ok(out)
    }

    fn remove(&mut self, key: &str) -> Result<(), IoError> {
        self.index.remove(key);
        Ok(())
    }
}
