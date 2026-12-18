//! The program's folder and settings: `Alidian` in the user's home folder (the
//! same on every computer, and outside the folders cloud services move),
//! with `alidian-mcp.json` in it holding the extra folders allowed, the ports,
//! the origins allowed to connect, and a secret made on the first run.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 47130;
pub const DEFAULT_HTTP_PORT: u16 = 47131;
/// The sites the page's socket is accepted from, besides any configured.
pub const ORIGINS: [&str; 3] = ["https://alidian.vercel.app", "http://localhost:5190", "http://127.0.0.1:5190"];
pub const FILE_NAME: &str = "alidian-mcp.json";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    folders: Vec<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    http_port: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    origins: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    http_origins: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    secret: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// The program's own folder, the default folder for agents' files.
    pub home: PathBuf,
    /// Every folder agents may use, made canonical, the home first.
    pub folders: Vec<PathBuf>,
    /// A folder allowed by a name that is not its canonical one (a mapped
    /// network drive, a link), and its canonical form: paths are taken, and
    /// shown, by the name the user gave.
    pub aliases: Vec<(PathBuf, PathBuf)>,
    pub port: u16,
    pub http_port: u16,
    /// Sites the page's socket is accepted from.
    pub origins: Vec<String>,
    /// Browser sites the HTTP endpoint is accepted from (none by default).
    pub http_origins: Vec<String>,
    /// 32 random bytes in hex: the HTTP endpoint's path, and the peers' key.
    pub secret: String,
    /// What could not be used, said when the program starts.
    pub warnings: Vec<String>,
}

/// A path as Windows writes it to people: without the `\\?\` prefix that
/// its canonical form carries (`\\?\UNC\` becomes `\\`).
pub fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

/// A path made canonical (links followed, the true case), written plainly.
pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let real = fs::canonicalize(path)?;
    Ok(if cfg!(windows) { PathBuf::from(strip_verbatim(&real.to_string_lossy())) } else { real })
}

fn set(v: Option<OsString>) -> Option<PathBuf> {
    v.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The user's home folder, from the environment `var` reads: USERPROFILE on
/// Windows (HOME when it is missing), HOME elsewhere.
pub fn home_dir_from(windows: bool, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if windows {
        set(var("USERPROFILE")).or_else(|| set(var("HOME")))
    } else {
        set(var("HOME"))
    }
}

/// The folder for programs' settings: APPDATA on Windows, Application
/// Support on macOS, XDG_CONFIG_HOME (when absolute) or ~/.config elsewhere.
pub fn config_dir_from(windows: bool, mac: bool, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if windows {
        return set(var("APPDATA"));
    }
    if mac {
        return home_dir_from(false, &var).map(|h| h.join("Library").join("Application Support"));
    }
    set(var("XDG_CONFIG_HOME")).filter(|p| p.is_absolute()).or_else(|| home_dir_from(false, &var).map(|h| h.join(".config")))
}

/// This computer's home folder.
pub fn home_dir() -> Option<PathBuf> {
    home_dir_from(cfg!(windows), |k| std::env::var_os(k))
}

/// This computer's settings folder.
pub fn config_dir() -> Option<PathBuf> {
    config_dir_from(cfg!(windows), cfg!(target_os = "macos"), |k| std::env::var_os(k))
}

/// The default folder: `ALIDIAN_HOME` when set, else `Alidian` in the home folder.
pub fn default_home() -> PathBuf {
    if let Some(home) = std::env::var_os("ALIDIAN_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    home_dir().map_or_else(|| PathBuf::from("Alidian"), |h| h.join("Alidian"))
}

/// Write a file only its owner may read (on Unix; a Windows profile is
/// already the user's own). With `new_only`, never over a file already there.
pub fn write_private(path: &Path, bytes: &[u8], new_only: bool) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true);
    if new_only {
        options.create_new(true);
    } else {
        options.create(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(0o600);
        let mut file = options.open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)
    }
    #[cfg(not(unix))]
    {
        options.open(path)?.write_all(bytes)
    }
}

/// Random bytes as hex.
pub fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(|e| format!("No random number could be made: {e}."))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

fn new_secret() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("No secret could be made: {e}."))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn good_secret(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn good_port(p: Option<u16>, default: u16) -> u16 {
    p.filter(|p| *p >= 1024).unwrap_or(default)
}

/// Make a new file whole or not at all: written beside it, then linked in
/// under its name, which fails when a file is already there. Another
/// program reading it never sees it half written.
fn publish_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tag = random_hex(8).map_err(std::io::Error::other)?;
    let beside = path.with_file_name(format!("{FILE_NAME}.{tag}.new"));
    write_private(&beside, bytes, true)?;
    let linked = fs::hard_link(&beside, path);
    let _ = fs::remove_file(&beside);
    match linked {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        // A file system without links: made in place, still never over another.
        Err(_) => write_private(path, bytes, true),
        Ok(()) => Ok(()),
    }
}

/// Move a file that cannot be read aside, under a name not taken.
fn set_aside(path: &Path) -> Option<PathBuf> {
    for n in 1..1000 {
        let aside = path.with_file_name(format!("{FILE_NAME}.damaged-{n}"));
        if !aside.exists() {
            return fs::rename(path, &aside).ok().map(|()| aside);
        }
    }
    None
}

impl Config {
    /// Read the settings, making the folder, the file and the secret on the
    /// first run. `extra` are folders given on the command line.
    pub fn load(home: Option<PathBuf>, extra: &[PathBuf]) -> Result<Config, String> {
        let home = home.unwrap_or_else(default_home);
        fs::create_dir_all(&home).map_err(|e| format!("The folder {} could not be made: {e}.", home.display()))?;
        let file = home.join(FILE_NAME);
        let mut warnings = Vec::new();
        let mut write = false;
        let mut found = None;
        // On the first run the file is made with its secret in one step; a
        // program started at the same moment that made it first wins, and
        // this one reads its secret, so every program shares one.
        for _ in 0..20 {
            match fs::read_to_string(&file) {
                Ok(text) => {
                    found = Some(match serde_json::from_str::<Saved>(&text) {
                        Ok(saved) => saved,
                        Err(e) => {
                            let aside = set_aside(&file);
                            warnings.push(format!("{} could not be read ({e}); it was set aside as {}, and a new one made.", file.display(), aside.map_or_else(|| "nothing".into(), |a| a.display().to_string())));
                            write = true;
                            Saved::default()
                        }
                    });
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let fresh = Saved { secret: Some(new_secret()?), ..Saved::default() };
                    let text = serde_json::to_string_pretty(&fresh).map_err(|e| e.to_string())?;
                    match publish_new(&file, text.as_bytes()) {
                        Ok(()) => {
                            found = Some(fresh);
                            break;
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                        Err(e) => return Err(format!("{} could not be written: {e}.", file.display())),
                    }
                }
                Err(_) => {
                    write = true;
                    found = Some(Saved::default());
                    break;
                }
            }
        }
        let mut saved = found.ok_or_else(|| format!("{} could not be read.", file.display()))?;
        let secret = match saved.secret.as_deref().filter(|s| good_secret(s)) {
            Some(s) => s.to_string(),
            None => {
                let s = new_secret()?;
                saved.secret = Some(s.clone());
                write = true;
                s
            }
        };
        if write {
            let text = serde_json::to_string_pretty(&saved).map_err(|e| e.to_string())?;
            write_private(&file, text.as_bytes(), false).map_err(|e| format!("{} could not be written: {e}.", file.display()))?;
        }
        let canonical_home = canonical(&home).map_err(|e| format!("The folder {} could not be read: {e}.", home.display()))?;
        let mut folders = vec![canonical_home.clone()];
        let mut aliases = Vec::new();
        let mut alias = |given: &Path, c: &Path| {
            let given = std::path::absolute(given).unwrap_or_else(|_| given.to_path_buf());
            if given != c && !aliases.iter().any(|(g, _): &(PathBuf, PathBuf)| g == &given) {
                aliases.push((given, c.to_path_buf()));
            }
        };
        alias(&home, &canonical_home);
        for f in saved.folders.iter().chain(extra.iter()) {
            match canonical(f) {
                Ok(c) if c.is_dir() => {
                    alias(f, &c);
                    if !folders.contains(&c) {
                        folders.push(c);
                    }
                }
                _ => warnings.push(format!("The folder {} is gone or is not a folder: skipped.", f.display())),
            }
        }
        let mut origins: Vec<String> = ORIGINS.iter().map(|o| o.to_string()).collect();
        origins.extend(saved.origins.iter().filter(|o| !origins.contains(o)).cloned().collect::<Vec<_>>());
        Ok(Config {
            home: canonical_home,
            folders,
            aliases,
            port: good_port(saved.port, DEFAULT_PORT),
            http_port: good_port(saved.http_port, DEFAULT_HTTP_PORT),
            origins,
            http_origins: saved.http_origins,
            secret,
            warnings,
        })
    }
}
