//! A double-click: started with no arguments in a console window (not by an
//! agent, which talks through pipes), alidian-mcp greets the person, asks once,
//! copies itself to a place it can stay, and sets up the agents it finds.

use alidian_mcp::install::Env;
use alidian_mcp::setup::{double_clicked, lasting_place, place_program, welcome};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-setup-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn only_a_bare_start_in_a_console_is_a_double_click() {
    assert!(double_clicked(&[], true));
    assert!(!double_clicked(&[], false), "an agent starts it through pipes");
    assert!(!double_clicked(&["--http".to_string()], true), "options mean the person wants the server");
}

#[test]
fn the_lasting_place_is_the_users_programs_folder() {
    let local = PathBuf::from("C:/Users/me/AppData/Local");
    assert_eq!(lasting_place(true, Some(local.clone()), None).unwrap(), local.join("Programs").join("alidian-mcp").join("alidian-mcp.exe"));
    let home = PathBuf::from("/home/me");
    assert_eq!(lasting_place(false, None, Some(home.clone())).unwrap(), home.join(".local").join("bin").join("alidian-mcp"));
    assert!(lasting_place(true, None, None).is_none());
}

#[test]
fn the_program_is_copied_to_its_place_once() {
    let dir = scratch("place");
    let from = dir.join("Downloads").join("alidian-mcp-windows-x64.exe");
    fs::create_dir_all(from.parent().unwrap()).unwrap();
    fs::write(&from, b"the program v2").unwrap();
    let to = dir.join("Programs").join("alidian-mcp").join("alidian-mcp.exe");
    assert!(place_program(&from, &to).unwrap(), "copied, its folder made");
    assert_eq!(fs::read(&to).unwrap(), b"the program v2");
    assert!(!place_program(&to, &to).unwrap(), "run from its place: nothing to copy");
    // An older copy there is replaced by this one.
    fs::write(&to, b"the program v1").unwrap();
    assert!(place_program(&from, &to).unwrap());
    assert_eq!(fs::read(&to).unwrap(), b"the program v2");
}

fn fake_env<'a>(home: PathBuf, ran: &'a RefCell<Vec<String>>) -> impl Fn(PathBuf) -> Env<'a> + 'a {
    move |exe: PathBuf| Env {
        home: home.clone(),
        config_dir: home.join(".config"),
        exe,
        has: Box::new(|name| name == "claude"),
        run: Box::new(move |program, args| {
            ran.borrow_mut().push(format!("{program} {}", args.join(" ")));
            if args.get(1).map(String::as_str) == Some("get") { Err("not found".into()) } else { Ok(String::new()) }
        }),
    }
}

#[test]
fn a_double_click_asks_then_copies_itself_and_sets_up_the_agents() {
    let dir = scratch("welcome");
    let from = dir.join("alidian-mcp-windows-x64.exe");
    fs::write(&from, b"the program").unwrap();
    let to = dir.join("Programs").join("alidian-mcp.exe");
    let ran = RefCell::new(Vec::new());
    let mut out = Vec::new();
    let code = welcome(&mut "\n\n".as_bytes(), &mut out, fake_env(dir.clone(), &ran), &from, Some(to.clone()));
    let said = String::from_utf8(out).unwrap();
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("[Y/n]"), "it asks first: {said}");
    assert!(to.is_file(), "copied to its place");
    assert!(ran.borrow().iter().any(|r| r == &format!("claude mcp add --scope user alidian -- {}", to.display())), "the agents start the copy: {:?}", ran.borrow());
    assert!(said.contains("Claude Code"), "{said}");
    assert!(said.contains("Let an AI agent work here"), "what to do next: {said}");
    assert!(said.contains("Press Enter"), "the window stays until read: {said}");
}

#[test]
fn a_double_click_answered_no_changes_nothing() {
    let dir = scratch("welcome-no");
    let from = dir.join("alidian-mcp.exe");
    fs::write(&from, b"the program").unwrap();
    let to = dir.join("Programs").join("alidian-mcp.exe");
    let ran = RefCell::new(Vec::new());
    let mut out = Vec::new();
    welcome(&mut "n\n\n".as_bytes(), &mut out, fake_env(dir.clone(), &ran), &from, Some(to.clone()));
    assert!(!to.exists());
    assert!(ran.borrow().is_empty());
    assert!(String::from_utf8(out).unwrap().contains("alidian-mcp install"), "says how to do it later");
}
