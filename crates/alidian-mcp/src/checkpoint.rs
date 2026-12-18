//! Checkpoints: the project and the clips as they were before an agent
//! changed them, kept as files in the program's folder (the newest 100, within 1 GB; the
//! same content twice is kept once), to be put back by alidian_checkpoint.
//!
//! A checkpoint file is two lines: a head (`{"at", "note", "sum"}`), read
//! alone to list it, then the body (`{"project", "clips"}`). A file of one
//! line holding all of it (made before heads) is read whole.

use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const KEPT: usize = 100;
/// At most this many bytes of checkpoints are kept; the newest always.
pub const KEPT_BYTES: u64 = 1 << 30;

pub struct Store {
    dir: PathBuf,
    most: usize,
    most_bytes: u64,
}

/// A head is never longer than this; a longer first line is an older, whole file.
const MOST_HEAD: u64 = 64 << 10;

/// A checkpoint's head: its own first line, or, for an older file, the whole.
fn head(path: &Path) -> Option<Value> {
    let file = fs::File::open(path).ok()?;
    let mut line = String::new();
    std::io::BufReader::new(file.take(MOST_HEAD)).read_line(&mut line).ok()?;
    match serde_json::from_str::<Value>(line.trim_end()) {
        Ok(v) if v.get("at").is_some() => Some(v),
        _ => serde_json::from_str(&fs::read_to_string(path).ok()?).ok(),
    }
}

fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// UTC now as "20261217-104200".
fn stamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, of_day) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}-{:02}{:02}{:02}", of_day / 3600, of_day / 60 % 60, of_day % 60)
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        Store::with_budget(dir, KEPT, KEPT_BYTES)
    }

    /// A store keeping at most `most` checkpoints and `most_bytes` bytes of them.
    pub fn with_budget(dir: PathBuf, most: usize, most_bytes: u64) -> Store {
        Store { dir, most: most.max(1), most_bytes }
    }

    fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = fs::read_dir(&self.dir).map(|d| d.flatten().filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".json")).map(str::to_string)).filter(|n| valid(n)).collect()).unwrap_or_default();
        ids.sort_by(|a, b| order(b).cmp(&order(a)));
        ids
    }

    /// Keep a checkpoint, unless it holds the same as the newest. Its listing comes back.
    pub fn save(&self, note: &str, project: &str, clips: &str) -> Result<Option<Value>, String> {
        fs::create_dir_all(&self.dir).map_err(|e| format!("The checkpoints folder could not be made: {e}."))?;
        let sum = hash(project) ^ hash(clips).rotate_left(1);
        if let Some(newest) = self.ids().first() {
            if head(&self.dir.join(format!("{newest}.json"))).and_then(|v| v["sum"].as_u64()) == Some(sum) {
                return Ok(None);
            }
        }
        // One past the highest number of this second: a number freed by a
        // deleted checkpoint is never used again, so the newest sorts first.
        // The file is made new: another program saving in the same second
        // takes the next number, never this one's file.
        let base = stamp();
        let highest = self.ids().iter().filter_map(|id| id.strip_prefix(&base).and_then(|n| n.strip_prefix('-')).and_then(|n| n.parse::<u64>().ok())).max().unwrap_or(0);
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let text = format!("{}\n{}", json!({ "at": at, "note": note, "sum": sum }), json!({ "project": project, "clips": clips }));
        let mut made = None;
        for n in highest + 1..highest + 1000 {
            let id = format!("{base}-{n}");
            match fs::OpenOptions::new().write(true).create_new(true).open(self.dir.join(format!("{id}.json"))) {
                Ok(mut file) => {
                    file.write_all(text.as_bytes()).map_err(|e| format!("The checkpoint could not be written: {e}."))?;
                    made = Some(id);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("The checkpoint could not be written: {e}.")),
            }
        }
        let id = made.ok_or("The checkpoint could not be written: no free name.")?;
        // The newest `most`, within `most_bytes`; the newest always stays.
        let mut used = 0u64;
        for (n, old) in self.ids().into_iter().enumerate() {
            let path = self.dir.join(format!("{old}.json"));
            used += fs::metadata(&path).map_or(0, |m| m.len());
            if n > 0 && (n >= self.most || used > self.most_bytes) {
                let _ = fs::remove_file(path);
            }
        }
        Ok(Some(json!({ "id": id, "at": at, "note": note })))
    }

    /// Every checkpoint, newest first.
    pub fn list(&self) -> Vec<Value> {
        self.ids()
            .into_iter()
            .filter_map(|id| {
                let path = self.dir.join(format!("{id}.json"));
                let v = head(&path)?;
                let size = fs::metadata(&path).map_or(0, |m| m.len());
                Some(json!({ "id": id, "at": v["at"], "note": v["note"], "size": size }))
            })
            .collect()
    }

    /// A checkpoint's project and clips.
    pub fn read(&self, id: &str) -> Result<(String, String), String> {
        if !valid(id) {
            return Err(format!("There is no checkpoint \"{id}\"."));
        }
        let text = fs::read_to_string(self.dir.join(format!("{id}.json"))).map_err(|_| format!("There is no checkpoint \"{id}\"."))?;
        let body = text.split_once('\n').map_or(text.as_str(), |(_, body)| body);
        let v: Value = serde_json::from_str(body).map_err(|_| format!("Checkpoint {id} could not be read."))?;
        Ok((v["project"].as_str().unwrap_or("").to_string(), v["clips"].as_str().unwrap_or("[]").to_string()))
    }
}

/// A checkpoint id: digits and dashes only.
fn valid(id: &str) -> bool {
    !id.is_empty() && id.len() < 40 && id.chars().all(|c| c.is_ascii_digit() || c == '-')
}

/// Ids sort by their time, then their number.
fn order(id: &str) -> (String, u64) {
    let (time, n) = id.rsplit_once('-').unwrap_or((id, "0"));
    (time.to_string(), n.parse().unwrap_or(0))
}
