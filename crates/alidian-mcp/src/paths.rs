//! The guard on every path an agent names: it must lead inside one of the
//! allowed folders once `..` and links are followed; names Windows keeps for
//! devices are refused everywhere; a file being saved never takes a name
//! already there.

use crate::config::{canonical, Config};
use serde_json::{json, Value};
use std::fs;
use std::path::{Component, Path, PathBuf};

const DEVICES: [&str; 22] = ["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"];

pub struct Folders {
    roots: Vec<PathBuf>,
    home: PathBuf,
    /// Allowed folders by the names the user gave, and their canonical forms.
    aliases: Vec<(PathBuf, PathBuf)>,
}

/// A size in plain words: whole megabytes as "N MB", else bytes.
fn size_text(n: u64) -> String {
    if n >= 1 << 20 && n % (1 << 20) == 0 { format!("{} MB", n >> 20) } else { format!("{n} bytes") }
}

/// A file read whole, refused unread when larger than `most`.
pub fn read_small(path: &Path, most: u64) -> Result<Vec<u8>, String> {
    let len = fs::metadata(path).map_err(|e| format!("{} could not be read: {e}.", path.display()))?.len();
    if len > most {
        return Err(format!("{} is {len} bytes: at most {} is read here.", path.display(), size_text(most)));
    }
    fs::read(path).map_err(|e| format!("{} could not be read: {e}.", path.display()))
}

/// Move a file to a name of its own, never over a file there: the name is
/// taken first (made new and empty), then the file is moved onto it, or
/// copied when the move cannot cross drives. A name already taken fails
/// with `AlreadyExists`, the file kept to place under another.
pub fn move_new(from: &Path, to: &Path) -> std::io::Result<u64> {
    let size = fs::metadata(from)?.len();
    fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    if fs::rename(from, to).is_err() {
        if let Err(e) = fs::copy(from, to) {
            let _ = fs::remove_file(to);
            return Err(e);
        }
        let _ = fs::remove_file(from);
    }
    Ok(size)
}

/// A path with `.` and `..` worked out by its text alone.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn bad_name(asked: &str) -> Option<String> {
    if asked.contains('\0') {
        return Some("A path cannot hold a NUL character.".into());
    }
    if asked.starts_with("\\\\?\\") || asked.starts_with("\\\\.\\") || asked.starts_with("//?/") || asked.starts_with("//./") {
        return Some(format!("\"{asked}\" names a device path, which agents may not use."));
    }
    // A network place (\\host\share, //host/share, or the two slashes mixed):
    // refused before anything is looked up, so no connection is ever made to
    // it (on Windows, one would hand the host the user's sign-in hash).
    if asked.starts_with("\\\\") || asked.starts_with("//") || asked.starts_with("\\/") || asked.starts_with("/\\") {
        return Some(format!("\"{asked}\" names a network place, which agents may not use: copy the files into the Alidian folder."));
    }
    for part in asked.split(['/', '\\']) {
        let stem = part.split('.').next().unwrap_or("").trim().to_lowercase();
        if DEVICES.contains(&stem.as_str()) {
            return Some(format!("\"{part}\" is a name Windows keeps for a device: choose another."));
        }
    }
    None
}

impl Folders {
    pub fn new(config: &Config) -> Folders {
        Folders { roots: config.folders.clone(), home: config.home.clone(), aliases: config.aliases.clone() }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// A path as agents may name it: under an allowed folder's given name
    /// when it has one (`Z:\Scans`, not the network place it stands for).
    pub fn show(&self, p: &Path) -> String {
        for (given, real) in &self.aliases {
            if let Ok(rest) = p.strip_prefix(real) {
                return if rest.as_os_str().is_empty() { given.display().to_string() } else { given.join(rest).display().to_string() };
            }
        }
        p.display().to_string()
    }

    fn inside(&self, p: &Path) -> bool {
        self.roots.iter().any(|r| p.starts_with(r))
    }

    /// Whether a path is inside by its text alone (ignoring case on Windows,
    /// whose file names ignore it), checked before the file system is asked
    /// anything about it.
    fn inside_text(&self, p: &Path) -> bool {
        let given = self.aliases.iter().map(|(g, _)| g);
        if cfg!(windows) {
            let low = |q: &Path| PathBuf::from(q.to_string_lossy().to_lowercase());
            let p = low(p);
            self.roots.iter().chain(given).any(|r| p.starts_with(low(r)))
        } else {
            self.roots.iter().chain(given).any(|r| p.starts_with(r))
        }
    }

    fn outside(&self, asked: &str) -> String {
        let list: Vec<String> = self.roots.iter().map(|r| self.show(r)).collect();
        format!("\"{asked}\" is outside the folders agents may use: {}.", list.join(", "))
    }

    /// Where an asked path leads, from the default folder when relative: its
    /// `..` worked out, then the nearest folder of it that is there made
    /// canonical (links followed, the true case), which must be inside.
    fn place(&self, asked: &str) -> Result<PathBuf, String> {
        if let Some(why) = bad_name(asked) {
            return Err(why);
        }
        let given = Path::new(asked);
        let full = lexical(&if given.is_absolute() { given.to_path_buf() } else { self.home.join(given) });
        // Inside by its text first: nothing outside is looked up or followed.
        if !self.inside_text(&full) {
            return Err(self.outside(asked));
        }
        let mut there = full.as_path();
        while !there.exists() {
            there = there.parent().ok_or_else(|| self.outside(asked))?;
        }
        let real = canonical(there).map_err(|_| self.outside(asked))?;
        if !self.inside(&real) {
            return Err(self.outside(asked));
        }
        let rest = full.strip_prefix(there).map_err(|_| self.outside(asked))?;
        Ok(if rest.as_os_str().is_empty() { real } else { real.join(rest) })
    }

    /// Whether a place to write is inside the allowed folders, links followed
    /// as far as they exist; nothing is made.
    pub fn check(&self, asked: &str) -> Result<(), String> {
        self.place(asked).map(|_| ())
    }

    /// A file or folder that is there, to read.
    pub fn existing(&self, asked: &str) -> Result<PathBuf, String> {
        let place = self.place(asked)?;
        let real = canonical(&place).map_err(|_| format!("\"{asked}\" was not found in the folders agents may use."))?;
        if !self.inside(&real) {
            return Err(self.outside(asked));
        }
        Ok(real)
    }

    /// A new file to write: `asked` (or `fallback` in the default folder when
    /// empty, or inside `asked` when it is a folder), its folder made when
    /// missing, its name given " (2)", " (3)", ... when taken.
    pub fn new_file(&self, asked: &str, fallback: &str) -> Result<PathBuf, String> {
        if let Some(why) = bad_name(fallback) {
            return Err(why);
        }
        let mut target = if asked.trim().is_empty() { self.home.join(fallback) } else { self.place(asked)? };
        // A folder: one there, one named with a slash at the end, or a new
        // name without an extension (Alidian's files all have one).
        let new_folder = !target.exists() && (asked.ends_with(['/', '\\']) || target.extension().is_none()) && !asked.trim().is_empty();
        if target.is_dir() || new_folder {
            target = target.join(fallback);
        }
        let name = target.file_name().map(|n| n.to_string_lossy().to_string()).ok_or_else(|| format!("\"{asked}\" names no file."))?;
        if name.ends_with('.') || name.ends_with(' ') {
            return Err(format!("\"{name}\" cannot end with a dot or a space."));
        }
        let parent = target.parent().map(Path::to_path_buf).ok_or_else(|| self.outside(asked))?;
        // The nearest folder that is there must be inside, links followed.
        let mut there = parent.as_path();
        while !there.exists() {
            there = there.parent().ok_or_else(|| self.outside(asked))?;
        }
        let real = canonical(there).map_err(|_| self.outside(asked))?;
        if !self.inside(&real) {
            return Err(self.outside(asked));
        }
        fs::create_dir_all(&parent).map_err(|e| format!("The folder {} could not be made: {e}.", parent.display()))?;
        let real_parent = canonical(&parent).map_err(|_| self.outside(asked))?;
        if !self.inside(&real_parent) {
            return Err(self.outside(asked));
        }
        let (stem, ext) = match name.rsplit_once('.') {
            Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
            _ => (name.clone(), String::new()),
        };
        let mut candidate = real_parent.join(&name);
        let mut n = 2;
        while candidate.symlink_metadata().is_ok() {
            if n > 10_000 {
                return Err(format!("Too many files are called {name}."));
            }
            candidate = real_parent.join(format!("{stem} ({n}){ext}"));
            n += 1;
        }
        Ok(candidate)
    }

    /// What a folder holds (the default folder when none is asked), folders
    /// first, then files, by name; at most `most`.
    pub fn list(&self, asked: Option<&str>, most: usize) -> Result<Value, String> {
        let folder = match asked {
            Some(a) if !a.trim().is_empty() => self.existing(a)?,
            _ => self.home.clone(),
        };
        if !folder.is_dir() {
            return Err(format!("{} is not a folder.", folder.display()));
        }
        let mut entries: Vec<(bool, String, u64, u64)> = Vec::new();
        for e in fs::read_dir(&folder).map_err(|e| format!("{} could not be read: {e}.", folder.display()))?.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            entries.push((meta.is_dir(), e.file_name().to_string_lossy().to_string(), meta.len(), modified));
        }
        entries.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let more = entries.len() > most;
        let listed: Vec<Value> = entries
            .into_iter()
            .take(most)
            .map(|(dir, name, size, modified)| if dir { json!({ "name": name, "kind": "folder" }) } else { json!({ "name": name, "kind": "file", "size": size, "modified": modified }) })
            .collect();
        Ok(json!({ "folder": self.show(&folder), "entries": listed, "more": more, "roots": self.roots.iter().map(|r| self.show(r)).collect::<Vec<_>>() }))
    }
}
