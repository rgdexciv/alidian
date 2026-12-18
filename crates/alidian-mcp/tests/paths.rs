//! The program's folder and the guard on every path an agent names: inside
//! the allowed folders only, nothing written over, and the same on every
//! computer.

use alidian_mcp::config::Config;
use alidian_mcp::paths::Folders;
use std::fs;
use std::path::PathBuf;

/// A fresh, empty folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_first_run_makes_the_folder_and_a_secret() {
    let root = scratch("first");
    let home = root.join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    assert!(home.is_dir(), "the folder is made");
    assert!(home.join("alidian-mcp.json").is_file(), "with its config file");
    assert_eq!(config.secret.len(), 64, "a 32-byte secret, in hex");
    assert!(config.secret.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(config.port, 47130);
    assert_eq!(config.http_port, 47131);
    assert!(config.origins.iter().any(|o| o == "https://alidian.vercel.app"));
    let again = Config::load(Some(home.clone()), &[]).unwrap();
    assert_eq!(again.secret, config.secret, "the secret is kept");
    let other = Config::load(Some(root.join("Other")), &[]).unwrap();
    assert_ne!(other.secret, config.secret, "every computer gets its own");
}

#[test]
fn a_damaged_config_is_set_aside_not_overwritten() {
    let home = scratch("damaged").join("Alidian");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("alidian-mcp.json"), "{ not json").unwrap();
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    let aside: Vec<_> = fs::read_dir(&home).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.starts_with("alidian-mcp.json.damaged")).collect();
    assert_eq!(aside.len(), 1, "the damaged file is kept beside");
    assert_eq!(fs::read_to_string(home.join(&aside[0])).unwrap(), "{ not json");
    assert_eq!(config.port, 47130);
    assert!(config.warnings.iter().any(|w| w.contains("could not be read")));
}

#[test]
fn a_relative_path_is_inside_the_default_folder() {
    let home = scratch("relative").join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    fs::write(home.join("site.las"), b"LASF").unwrap();
    let folders = Folders::new(&config);
    let found = folders.existing("site.las").unwrap();
    assert_eq!(fs::read(found).unwrap(), b"LASF");
    assert!(folders.existing("missing.las").unwrap_err().contains("missing.las"));
}

#[test]
fn paths_outside_are_refused_with_the_folder_list() {
    let root = scratch("outside");
    let home = root.join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    fs::write(root.join("secret.txt"), b"keep out").unwrap();
    let folders = Folders::new(&config);
    let outside = root.join("secret.txt").to_string_lossy().to_string();
    for asked in [outside.as_str(), "../secret.txt", "sub/../../secret.txt"] {
        let why = folders.existing(asked).unwrap_err();
        assert!(why.contains("outside") && why.contains("Alidian"), "{asked}: {why}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("secret.txt"), home.join("link.txt")).unwrap();
        assert!(folders.existing("link.txt").unwrap_err().contains("outside"), "a link that leads out is refused");
        std::os::unix::fs::symlink(&root, home.join("door")).unwrap();
        assert!(folders.new_file("door/planted.txt", "x.txt").unwrap_err().contains("outside"), "so is a folder link");
    }
    for bad in ["CON", "nul.txt", "sub/AUX", "a\0b.las", "\\\\?\\C:\\Windows\\win.ini", "COM1.las"] {
        assert!(folders.new_file(bad, "x.txt").is_err(), "{bad:?} is refused");
        assert!(folders.existing(bad).is_err(), "{bad:?} is refused");
    }
}

#[test]
fn an_allowed_extra_folder_works() {
    let root = scratch("extra");
    let extra = root.join("Scans");
    fs::create_dir_all(&extra).unwrap();
    fs::write(extra.join("tile.laz"), b"LASF").unwrap();
    let config = Config::load(Some(root.join("Alidian")), &[extra.clone()]).unwrap();
    let folders = Folders::new(&config);
    assert!(folders.existing(&extra.join("tile.laz").to_string_lossy()).is_ok());
    assert!(folders.roots().len() == 2);
    // Folders named in the config file count too; ones that are gone are skipped with a warning.
    let home = root.join("Alidian");
    fs::write(home.join("alidian-mcp.json"), serde_json::json!({ "folders": [extra, root.join("Gone")], "secret": "ab".repeat(32) }).to_string()).unwrap();
    let config = Config::load(Some(home), &[]).unwrap();
    assert_eq!(Folders::new(&config).roots().len(), 2);
    assert!(config.warnings.iter().any(|w| w.contains("Gone")));
}

#[test]
fn a_new_file_never_takes_an_existing_name() {
    let home = scratch("newfile").join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    let folders = Folders::new(&config);
    let first = folders.new_file("out/a.csv", "x.csv").unwrap();
    assert_eq!(first, home.join("out").join("a.csv"), "a sub-folder inside is made");
    assert!(home.join("out").is_dir());
    fs::write(&first, "1").unwrap();
    let second = folders.new_file("out/a.csv", "x.csv").unwrap();
    assert_eq!(second.file_name().unwrap(), "a (2).csv");
    fs::write(&second, "2").unwrap();
    assert_eq!(folders.new_file("out/a.csv", "x.csv").unwrap().file_name().unwrap(), "a (3).csv");
    // No name given: the default name, in the default folder.
    assert_eq!(folders.new_file("", "alidian-view.png").unwrap(), home.join("alidian-view.png"));
    // A folder given: the default name inside it.
    assert_eq!(folders.new_file("out", "alidian-view.png").unwrap(), home.join("out").join("alidian-view.png"));
    fs::write(home.join("notes"), "").unwrap();
    assert_eq!(folders.new_file("notes", "x").unwrap().file_name().unwrap(), "notes (2)");
}

#[test]
fn listing_is_capped_and_sorted() {
    let home = scratch("list").join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    fs::create_dir_all(home.join("b-folder")).unwrap();
    for i in 0..30 {
        fs::write(home.join(format!("f{i:02}.las")), vec![0u8; i]).unwrap();
    }
    let folders = Folders::new(&config);
    let listed = folders.list(None, 10).unwrap();
    let entries = listed["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 10);
    assert_eq!(entries[0]["name"], "b-folder");
    assert_eq!(entries[0]["kind"], "folder");
    assert_eq!(entries[1]["name"], "alidian-mcp.json");
    assert_eq!(listed["more"], true);
    assert_eq!(listed["folder"], home.to_string_lossy().to_string());
    assert!(listed["roots"].as_array().unwrap().len() == 1);
    let sub = folders.list(Some("b-folder"), 10).unwrap();
    assert!(sub["entries"].as_array().unwrap().is_empty());
    assert!(folders.list(Some(".."), 10).is_err());
}

#[test]
fn windows_verbatim_paths_are_written_plainly() {
    use alidian_mcp::config::strip_verbatim;
    assert_eq!(strip_verbatim(r"\\?\C:\Users\me\Alidian"), r"C:\Users\me\Alidian");
    assert_eq!(strip_verbatim(r"\\?\UNC\server\share\Alidian"), r"\\server\share\Alidian");
    assert_eq!(strip_verbatim(r"C:\Users\me\Alidian"), r"C:\Users\me\Alidian");
    assert_eq!(strip_verbatim("/home/me/Alidian"), "/home/me/Alidian");
}

#[test]
fn a_path_given_in_another_case_or_through_a_parent_still_finds_its_place() {
    let home = scratch("case").join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    fs::create_dir_all(home.join("Scans")).unwrap();
    fs::write(home.join("Scans").join("site.las"), b"LASF").unwrap();
    let folders = Folders::new(&config);
    // Through a sub-folder and back: still inside.
    assert!(folders.existing("Scans/../Scans/site.las").is_ok());
    assert!(folders.new_file("Scans/../out/a.csv", "x").is_ok());
    // On a file system that ignores case, the other case is the same place.
    let upper = home.join("SCANS").join("SITE.LAS");
    if upper.exists() {
        assert!(folders.existing(&upper.to_string_lossy()).is_ok());
    }
}

#[test]
fn network_paths_are_refused_before_anything_is_touched() {
    let home = scratch("unc").join("Alidian");
    let config = Config::load(Some(home), &[]).unwrap();
    let folders = Folders::new(&config);
    for asked in [r"\\203.0.113.9\share\site.las", "//203.0.113.9/share/site.las", r"\\203.0.113.9\share\new\", r"\\?\UNC\203.0.113.9\share\a.las"] {
        let why = folders.existing(asked).unwrap_err();
        assert!(why.contains("network") || why.contains("device"), "{asked}: {why}");
        assert!(folders.new_file(asked, "a.las").is_err(), "{asked}");
        assert!(folders.check(asked).is_err(), "{asked}");
    }
}

#[test]
fn a_path_outside_is_refused_by_its_text_first() {
    let home = scratch("lexical").join("Alidian");
    let config = Config::load(Some(home.clone()), &[]).unwrap();
    let folders = Folders::new(&config);
    // A folder beside the home that does not exist: refused as outside, not "not found".
    let beside = home.parent().unwrap().join("Elsewhere").join("x.las");
    assert!(folders.existing(&beside.to_string_lossy()).unwrap_err().contains("outside"));
    assert!(folders.new_file(&beside.to_string_lossy(), "x.las").unwrap_err().contains("outside"));
    assert!(!home.parent().unwrap().join("Elsewhere").exists(), "nothing made outside");
    // Inside written in another case (Windows): still inside.
    if cfg!(windows) {
        let upper = PathBuf::from(home.to_string_lossy().to_uppercase()).join("new.csv");
        assert!(folders.new_file(&upper.to_string_lossy(), "new.csv").is_ok());
    }
    // A link outside that leads inside is still a path outside by its text:
    // nothing outside is followed before the text is found inside.
    #[cfg(unix)]
    {
        let link = home.parent().unwrap().join("door");
        std::os::unix::fs::symlink(&home, &link).unwrap();
        fs::write(home.join("site.las"), b"LASF").unwrap();
        assert!(folders.existing(&link.join("site.las").to_string_lossy()).unwrap_err().contains("outside"));
        assert!(folders.new_file(&link.join("b.csv").to_string_lossy(), "b.csv").unwrap_err().contains("outside"));
    }
}

#[test]
fn the_home_and_settings_folders_come_from_the_usual_places() {
    use alidian_mcp::config::{config_dir_from, home_dir_from};
    use std::ffi::OsString;
    let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| OsString::from(v));
    // Windows: the user's profile, and Roaming for settings.
    assert_eq!(home_dir_from(true, env(&[("USERPROFILE", r"C:\Users\ana"), ("HOME", "/x")])), Some(PathBuf::from(r"C:\Users\ana")));
    assert_eq!(config_dir_from(true, false, env(&[("APPDATA", r"C:\Users\ana\AppData\Roaming")])), Some(PathBuf::from(r"C:\Users\ana\AppData\Roaming")));
    // Linux: HOME, and XDG_CONFIG_HOME or ~/.config.
    assert_eq!(home_dir_from(false, env(&[("HOME", "/home/ana")])), Some(PathBuf::from("/home/ana")));
    assert_eq!(config_dir_from(false, false, env(&[("HOME", "/home/ana")])), Some(PathBuf::from("/home/ana/.config")));
    assert_eq!(config_dir_from(false, false, env(&[("HOME", "/home/ana"), ("XDG_CONFIG_HOME", "/cfg")])), Some(PathBuf::from("/cfg")));
    // A relative XDG_CONFIG_HOME is ignored, as the XDG rules say.
    assert_eq!(config_dir_from(false, false, env(&[("HOME", "/home/ana"), ("XDG_CONFIG_HOME", "cfg")])), Some(PathBuf::from("/home/ana/.config")));
    // macOS: Application Support.
    assert_eq!(config_dir_from(false, true, env(&[("HOME", "/Users/ana")])), Some(PathBuf::from("/Users/ana/Library/Application Support")));
    // Nothing set, or set empty: none.
    assert_eq!(home_dir_from(false, env(&[("HOME", "")])), None);
    assert_eq!(config_dir_from(true, false, env(&[])), None);
}

#[test]
fn programs_started_together_on_the_first_run_share_one_secret() {
    for round in 0..5 {
        let home = scratch(&format!("together-{round}")).join("Alidian");
        let start = std::sync::Arc::new(std::sync::Barrier::new(8));
        let secrets: Vec<String> = (0..8)
            .map(|_| {
                let home = home.clone();
                let start = start.clone();
                std::thread::spawn(move || {
                    start.wait();
                    Config::load(Some(home), &[]).unwrap().secret
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect();
        assert!(secrets.iter().all(|s| s == &secrets[0]), "round {round}: one secret for all");
        assert_eq!(Config::load(Some(home), &[]).unwrap().secret, secrets[0], "and it is the one kept");
    }
}

#[cfg(unix)]
#[test]
fn an_allowed_folder_reached_by_another_name_is_usable_by_that_name() {
    // As a mapped network drive (Z:\ for \\server\share): the folder the
    // user allowed is not written as its canonical form.
    let root = scratch("alias");
    let real = root.join("server-share");
    fs::create_dir_all(&real).unwrap();
    fs::write(real.join("tile.laz"), b"LASF").unwrap();
    let drive = root.join("Z");
    std::os::unix::fs::symlink(&real, &drive).unwrap();
    let config = Config::load(Some(root.join("Alidian")), &[drive.clone()]).unwrap();
    let folders = Folders::new(&config);
    assert!(folders.existing(&drive.join("tile.laz").to_string_lossy()).is_ok(), "read by the name the user gave");
    let made = folders.new_file(&drive.join("out.csv").to_string_lossy(), "x.csv").unwrap();
    assert!(made.starts_with(fs::canonicalize(&real).unwrap()), "{}", made.display());
    // Through it, a link leading outside is still refused.
    let outside = root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.las"), b"x").unwrap();
    std::os::unix::fs::symlink(&outside, real.join("escape")).unwrap();
    assert!(folders.existing(&drive.join("escape").join("secret.las").to_string_lossy()).unwrap_err().contains("outside"));
}

#[test]
fn a_file_moved_into_place_never_replaces_one_already_there() {
    let root = scratch("movenew");
    let from = root.join("incoming.part");
    fs::write(&from, b"new bytes").unwrap();
    let to = root.join("export.las");
    fs::write(&to, b"the user's file").unwrap();
    let err = alidian_mcp::paths::move_new(&from, &to).unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&to).unwrap(), b"the user's file");
    assert!(from.exists(), "the bytes are kept, to place under another name");
    let free = root.join("export (2).las");
    assert_eq!(alidian_mcp::paths::move_new(&from, &free).unwrap(), 9);
    assert_eq!(fs::read(&free).unwrap(), b"new bytes");
    assert!(!from.exists());
}

#[test]
fn a_file_read_whole_has_a_size_limit_checked_before_reading() {
    let root = scratch("small");
    let file = root.join("recipe.json");
    fs::write(&file, vec![b' '; 2_000]).unwrap();
    assert_eq!(alidian_mcp::paths::read_small(&file, 2_000).unwrap().len(), 2_000);
    let why = alidian_mcp::paths::read_small(&file, 1_999).unwrap_err();
    assert!(why.contains("2000 bytes") && why.contains("at most 1999"), "{why}");
}
