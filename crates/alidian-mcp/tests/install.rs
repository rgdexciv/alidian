//! Setup in one command: alidian-mcp install registers the server with every
//! agent found (changing only its own entry, keeping a copy of any file it
//! edits), uninstall takes it out again, doctor says what is wrong in plain
//! words, and the command line says every option.

use alidian_mcp::cli::{help, parse, Command};
use alidian_mcp::config::Config;
use alidian_mcp::install::{install, uninstall, Env};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-install-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct Fake {
    home: PathBuf,
    config_dir: PathBuf,
    on_path: Vec<&'static str>,
    ran: RefCell<Vec<String>>,
}

impl Fake {
    fn new(name: &str, on_path: Vec<&'static str>) -> Fake {
        let home = scratch(name);
        let config_dir = home.join(".config");
        Fake { home, config_dir, on_path, ran: RefCell::new(Vec::new()) }
    }
    fn env(&self) -> Env<'_> {
        Env {
            home: self.home.clone(),
            config_dir: self.config_dir.clone(),
            exe: PathBuf::from("/opt/alidian/alidian-mcp"),
            has: Box::new(move |name| self.on_path.contains(&name)),
            run: Box::new(move |program, args| {
                self.ran.borrow_mut().push(format!("{program} {}", args.join(" ")));
                if args.first().map(String::as_str) == Some("mcp") && args.get(1).map(String::as_str) == Some("get") {
                    Err("not found".into())
                } else {
                    Ok(String::new())
                }
            }),
        }
    }
}

fn read(p: &PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn only_agents_that_are_there_are_touched() {
    let f = Fake::new("none", vec![]);
    let done = install(&f.env(), &[]);
    assert!(done.iter().all(|o| !o.changed), "{done:?}");
    assert!(f.ran.borrow().is_empty());
    assert!(!f.home.join(".cursor").exists());
    // Cursor is there: its config is written.
    fs::create_dir_all(f.home.join(".cursor")).unwrap();
    let done = install(&f.env(), &[]);
    let cursor = done.iter().find(|o| o.agent == "Cursor").unwrap();
    assert!(cursor.changed, "{cursor:?}");
    assert_eq!(read(&f.home.join(".cursor").join("mcp.json"))["mcpServers"]["alidian"]["command"], "/opt/alidian/alidian-mcp");
}

#[test]
fn claude_and_agy_are_set_up_with_their_own_commands() {
    let f = Fake::new("cli", vec!["claude", "agy"]);
    let done = install(&f.env(), &[]);
    let ran = f.ran.borrow().clone();
    assert!(ran.contains(&"claude mcp add --scope user alidian -- /opt/alidian/alidian-mcp".to_string()), "{ran:?}");
    assert!(ran.contains(&"agy mcp add alidian /opt/alidian/alidian-mcp".to_string()), "{ran:?}");
    assert!(done.iter().any(|o| o.agent == "Claude Code" && o.changed));
    uninstall(&f.env(), &[]);
    let ran = f.ran.borrow().clone();
    assert!(ran.contains(&"claude mcp remove --scope user alidian".to_string()), "{ran:?}");
    assert!(ran.contains(&"agy mcp remove alidian".to_string()), "{ran:?}");
}

#[test]
fn a_json_config_keeps_its_other_servers_and_gets_a_backup_once() {
    let f = Fake::new("json", vec![]);
    let dir = f.home.join(".cursor");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("mcp.json");
    let before = json!({ "mcpServers": { "github": { "command": "gh-mcp" } }, "other": 1 });
    fs::write(&file, before.to_string()).unwrap();
    install(&f.env(), &[]);
    let after = read(&file);
    assert_eq!(after["mcpServers"]["github"]["command"], "gh-mcp");
    assert_eq!(after["other"], 1);
    assert_eq!(after["mcpServers"]["alidian"]["command"], "/opt/alidian/alidian-mcp");
    let backup = dir.join("mcp.json.alidian-backup");
    assert_eq!(read(&backup), before, "the file as it was is kept beside it");
    // A second install keeps the first backup.
    fs::write(&file, json!({ "mcpServers": { "github": { "command": "gh-mcp" } } }).to_string()).unwrap();
    install(&f.env(), &[]);
    assert_eq!(read(&backup), before);
}

#[test]
fn installing_twice_changes_nothing_the_second_time() {
    let f = Fake::new("twice", vec![]);
    fs::create_dir_all(f.home.join(".cursor")).unwrap();
    install(&f.env(), &[]);
    let first = fs::read_to_string(f.home.join(".cursor").join("mcp.json")).unwrap();
    let again = install(&f.env(), &[]);
    assert!(!again.iter().find(|o| o.agent == "Cursor").unwrap().changed);
    assert_eq!(fs::read_to_string(f.home.join(".cursor").join("mcp.json")).unwrap(), first);
}

#[test]
fn a_config_that_cannot_be_read_is_left_alone_and_said() {
    let f = Fake::new("broken", vec![]);
    let dir = f.home.join(".cursor");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("mcp.json"), "{ // a comment, not JSON\n}").unwrap();
    let done = install(&f.env(), &[]);
    let cursor = done.iter().find(|o| o.agent == "Cursor").unwrap();
    assert!(!cursor.changed);
    assert!(cursor.said.contains("could not be read"), "{}", cursor.said);
    assert_eq!(fs::read_to_string(dir.join("mcp.json")).unwrap(), "{ // a comment, not JSON\n}");
}

#[test]
fn vscode_and_gemini_get_their_own_shapes() {
    let f = Fake::new("vscode", vec!["gemini"]);
    let user = f.config_dir.join("Code").join("User");
    fs::create_dir_all(&user).unwrap();
    install(&f.env(), &[]);
    let vs = read(&user.join("mcp.json"));
    assert_eq!(vs["servers"]["alidian"]["type"], "stdio");
    assert_eq!(vs["servers"]["alidian"]["command"], "/opt/alidian/alidian-mcp");
    assert_eq!(read(&f.home.join(".gemini").join("settings.json"))["mcpServers"]["alidian"]["command"], "/opt/alidian/alidian-mcp");
}

#[test]
fn codex_toml_gets_one_section_and_keeps_the_rest() {
    let f = Fake::new("codex", vec![]);
    let dir = f.home.join(".codex");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.toml");
    fs::write(&file, "model = \"o4\"\n\n[mcp_servers.github]\ncommand = \"gh-mcp\"\n").unwrap();
    install(&f.env(), &[]);
    install(&f.env(), &[]);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("[mcp_servers.alidian]").count(), 1, "{text}");
    assert!(text.contains("model = \"o4\"") && text.contains("[mcp_servers.github]") && text.contains("command = \"gh-mcp\""));
    assert!(text.contains("command = '/opt/alidian/alidian-mcp'"), "{text}");
    uninstall(&f.env(), &[]);
    let text = fs::read_to_string(&file).unwrap();
    assert!(!text.contains("alidian"), "{text}");
    assert!(text.contains("[mcp_servers.github]"));
}

#[test]
fn uninstall_takes_only_our_entry() {
    let f = Fake::new("uninstall", vec![]);
    let dir = f.home.join(".cursor");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("mcp.json"), json!({ "mcpServers": { "github": { "command": "gh-mcp" } } }).to_string()).unwrap();
    install(&f.env(), &[]);
    uninstall(&f.env(), &[]);
    let after = read(&dir.join("mcp.json"));
    assert!(after["mcpServers"].get("alidian").is_none());
    assert_eq!(after["mcpServers"]["github"]["command"], "gh-mcp");
}

#[test]
fn only_limits_the_agents() {
    let f = Fake::new("only", vec!["claude", "agy"]);
    fs::create_dir_all(f.home.join(".cursor")).unwrap();
    let done = install(&f.env(), &["agy".to_string()]);
    assert!(f.ran.borrow().iter().all(|r| r.starts_with("agy")), "{:?}", f.ran.borrow());
    assert!(!f.home.join(".cursor").join("mcp.json").exists());
    assert_eq!(done.iter().filter(|o| o.changed).count(), 1);
}

#[test]
fn the_command_line_is_read_and_explained() {
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(matches!(parse(&args(&[])), Ok(Command::Serve(_))));
    match parse(&args(&["--http", "--port", "48000", "--allow", "/scans", "--allow", "/more", "--origin", "https://my.example"])).unwrap() {
        Command::Serve(o) => {
            assert!(o.http);
            assert_eq!(o.port, Some(48000));
            assert_eq!(o.allow.len(), 2);
            assert_eq!(o.origins, ["https://my.example"]);
        }
        _ => panic!("serve"),
    }
    assert!(matches!(parse(&args(&["install", "--only", "claude,agy"])), Ok(Command::Install(only, _)) if only == ["claude", "agy"]));
    assert!(matches!(parse(&args(&["uninstall"])), Ok(Command::Uninstall(_, _))));
    assert!(matches!(parse(&args(&["doctor"])), Ok(Command::Doctor(_))));
    assert!(matches!(parse(&args(&["--version"])), Ok(Command::Version)));
    assert!(matches!(parse(&args(&["-h"])), Ok(Command::Help)));
    assert!(parse(&args(&["--port", "80"])).unwrap_err().contains("1024"));
    assert!(parse(&args(&["--fly"])).unwrap_err().contains("--help"));
    let text = help();
    for word in ["--http", "--port", "--http-port", "--allow", "--origin", "--http-origin", "--home", "install", "uninstall", "doctor", "--only", "--version", "claude mcp add", "agy mcp add"] {
        assert!(text.contains(word), "help says {word}");
    }
}

#[tokio::test]
async fn doctor_says_each_thing_in_plain_words() {
    let home = scratch("doctor").join("Alidian");
    let mut c = Config::load(Some(home), &[]).unwrap();
    c.port = 48301;
    let c = std::sync::Arc::new(c);
    let said = alidian_mcp::doctor::doctor(&c).await;
    let all = said.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>().join("\n");
    assert!(all.contains("is ready"), "{all}");
    assert!(all.contains("No alidian-mcp is running"), "{all}");
    // With a hub and no tab.
    let link = alidian_mcp::hub::Link::start(c.clone(), "Claude Code".into()).await;
    let said = alidian_mcp::doctor::doctor(&c).await;
    let all = said.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>().join("\n");
    assert!(all.contains("holds port 48301"), "{all}");
    assert!(all.contains("No Alidian tab is connected"), "{all}");
    assert!(said.iter().any(|(ok, _)| !ok), "a missing tab is a problem");
    link.stop();
}

#[test]
fn antigravity_already_set_up_is_left_alone() {
    let home = scratch("agy-twice");
    let ran = RefCell::new(Vec::<String>::new());
    let env = Env {
        home: home.clone(),
        config_dir: home.join(".config"),
        exe: PathBuf::from("/opt/alidian/alidian-mcp"),
        has: Box::new(|name| name == "agy"),
        run: Box::new(|program, args| {
            ran.borrow_mut().push(format!("{program} {}", args.join(" ")));
            if args.first().map(String::as_str) == Some("mcp") && args.get(1).map(String::as_str) == Some("list") {
                Ok("NAME      TYPE   STATUS   COMMAND/URL\nalidian     stdio  enabled  /opt/alidian/alidian-mcp\nn8n       http   enabled  http://localhost:5678/mcp\n".into())
            } else {
                Ok(String::new())
            }
        }),
    };
    let done = install(&env, &[]);
    let agy = done.iter().find(|o| o.agent == "Antigravity").unwrap();
    assert!(!agy.changed, "{agy:?}");
    assert_eq!(agy.said, "already set up.");
    assert!(ran.borrow().iter().all(|r| !r.contains("mcp add")), "{:?}", ran.borrow());
    // Registered with another program: it is pointed at this one.
    let other = Env { exe: PathBuf::from("/elsewhere/alidian-mcp"), ..env };
    let done = install(&other, &[]);
    assert!(done.iter().find(|o| o.agent == "Antigravity").unwrap().changed);
    assert!(ran.borrow().iter().any(|r| r == "agy mcp add alidian /elsewhere/alidian-mcp"), "{:?}", ran.borrow());
}

#[test]
fn a_json_config_keeps_its_keys_in_their_order() {
    let f = Fake::new("order", vec![]);
    let dir = f.home.join(".cursor");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("mcp.json");
    fs::write(&file, r#"{"zeta": 1, "mcpServers": {"other": {"command": "x", "env": {"B": "1", "A": "2"}, "args": []}}, "alpha": true}"#).unwrap();
    install(&f.env(), &["cursor".into()]);
    let text = fs::read_to_string(&file).unwrap();
    let at = |k: &str| text.find(&format!("\"{k}\"")).unwrap_or_else(|| panic!("{k} in {text}"));
    assert!(at("zeta") < at("mcpServers") && at("mcpServers") < at("alpha"), "{text}");
    assert!(at("B") < at("A") && at("env") < at("args"), "{text}");
    assert!(at("other") < at("alidian"), "ours comes last: {text}");
    assert_eq!(read(&file)["mcpServers"]["alidian"]["command"], "/opt/alidian/alidian-mcp");
}

#[test]
fn a_codex_config_that_cannot_be_read_is_left_alone() {
    let f = Fake::new("codexbad", vec!["codex"]);
    let dir = f.home.join(".codex");
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.toml");
    let bytes = b"model = \"o3\"\n\xff\xfe not text\n".to_vec();
    fs::write(&file, &bytes).unwrap();
    let done = install(&f.env(), &["codex".into()]);
    assert_eq!(fs::read(&file).unwrap(), bytes, "not overwritten");
    let codex = done.iter().find(|o| o.agent == "Codex").unwrap();
    assert!(!codex.changed && codex.said.contains("could not be read"), "{codex:?}");
}

#[test]
fn claude_set_up_with_the_program_elsewhere_is_moved_to_this_one() {
    let ran = RefCell::new(Vec::<String>::new());
    let home = scratch("claudemoved");
    let log = &ran;
    let env = |command: &'static str| Env {
        home: home.clone(),
        config_dir: home.join(".config"),
        exe: PathBuf::from("/opt/alidian/alidian-mcp"),
        has: Box::new(|name| name == "claude"),
        run: Box::new(move |program, args| {
            log.borrow_mut().push(format!("{program} {}", args.join(" ")));
            if args.get(1).map(String::as_str) == Some("get") {
                Ok(format!("alidian:\n  Scope: User config (available in all your projects)\n  Type: stdio\n  Command: {command}\n  Args:\n  Environment:\n"))
            } else {
                Ok(String::new())
            }
        }),
    };
    let done = install(&env("/old/place/alidian-mcp"), &["claude".into()]);
    let said = ran.borrow().clone();
    assert!(said.contains(&"claude mcp remove --scope user alidian".to_string()), "{said:?}");
    assert!(said.contains(&"claude mcp add --scope user alidian -- /opt/alidian/alidian-mcp".to_string()), "{said:?}");
    assert!(done[0].changed, "{done:?}");
    ran.borrow_mut().clear();
    let done = install(&env("/opt/alidian/alidian-mcp"), &["claude".into()]);
    assert!(!done[0].changed && done[0].said.contains("already"), "{done:?}");
    assert!(!ran.borrow().iter().any(|r| r.contains("add")), "{:?}", ran.borrow());
}
