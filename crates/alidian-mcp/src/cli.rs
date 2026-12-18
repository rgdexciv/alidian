//! The command line.

use crate::config::Config;
use std::path::PathBuf;

#[derive(Debug, Default, Clone)]
pub struct Options {
    pub http: bool,
    pub port: Option<u16>,
    pub http_port: Option<u16>,
    pub allow: Vec<PathBuf>,
    pub origins: Vec<String>,
    pub http_origins: Vec<String>,
    pub home: Option<PathBuf>,
}

#[derive(Debug)]
pub enum Command {
    /// Speak MCP over stdio (what agents start), and over HTTP with --http.
    Serve(Options),
    Install(Vec<String>, Options),
    Uninstall(Vec<String>, Options),
    Doctor(Options),
    Help,
    Version,
}

pub fn help() -> String {
    format!(
        "alidian-mcp {} — lets AI agents drive the Alidian tab open in your browser.

  alidian-mcp                 speak MCP over stdio: what an agent starts
  alidian-mcp --http          also speak MCP over HTTP, for a tunnel to a web agent
  alidian-mcp install         add alidian to every agent found (Claude Code, Antigravity,
                            Cursor, VS Code, Gemini CLI, Codex); --only claude,agy,...
  alidian-mcp uninstall       take it out again; --only as above
  alidian-mcp doctor          say what works and what does not

Options:
  --port N          the port the Alidian tab connects to (47130)
  --http-port N     the HTTP port (47131)
  --allow DIR       a folder agents may use besides the Alidian folder (repeat)
  --origin URL      a site hosting Alidian whose tab may connect (repeat)
  --http-origin URL a browser site allowed to call the HTTP endpoint (repeat)
  --home DIR        the program's folder (the Alidian folder of your home folder)
  -h, --help        this
  --version         the version

By hand: claude mcp add alidian -- alidian-mcp, or agy mcp add alidian alidian-mcp.
Then open Alidian and switch on Allow agents in its Agents panel.",
        env!("CARGO_PKG_VERSION")
    )
}

fn port(v: Option<&String>) -> Result<u16, String> {
    v.and_then(|s| s.parse::<u16>().ok()).filter(|p| *p >= 1024).ok_or_else(|| "A port is a whole number from 1024 to 65535.".to_string())
}

pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut o = Options::default();
    let mut only: Vec<String> = Vec::new();
    let mut verb: Option<&str> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-h" | "--help" | "help" => return Ok(Command::Help),
            "-V" | "--version" => return Ok(Command::Version),
            "install" | "uninstall" | "doctor" if verb.is_none() => verb = Some(a.as_str()),
            "--http" => o.http = true,
            "--port" => o.port = Some(port(it.next())?),
            "--http-port" => o.http_port = Some(port(it.next())?),
            "--allow" => o.allow.push(PathBuf::from(it.next().ok_or("--allow needs a folder.")?)),
            "--origin" => o.origins.push(it.next().ok_or("--origin needs a site, such as https://alidian.example.")?.clone()),
            "--http-origin" => o.http_origins.push(it.next().ok_or("--http-origin needs a site.")?.clone()),
            "--home" => o.home = Some(PathBuf::from(it.next().ok_or("--home needs a folder.")?)),
            "--only" => only = it.next().ok_or("--only needs agents, such as claude,agy.")?.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect(),
            other => return Err(format!("There is no option \"{other}\": alidian-mcp --help lists them.")),
        }
    }
    for agent in &only {
        if !crate::install::AGENTS.contains(&agent.as_str()) {
            return Err(format!("There is no agent \"{agent}\": the agents are {}.", crate::install::AGENTS.join(", ")));
        }
    }
    Ok(match verb {
        Some("install") => Command::Install(only, o),
        Some("uninstall") => Command::Uninstall(only, o),
        Some("doctor") => Command::Doctor(o),
        _ => Command::Serve(o),
    })
}

/// The settings, with the command line's over the file's.
pub fn configure(o: &Options) -> Result<Config, String> {
    let mut c = Config::load(o.home.clone(), &o.allow)?;
    if let Some(p) = o.port {
        c.port = p;
    }
    if let Some(p) = o.http_port {
        c.http_port = p;
    }
    for origin in &o.origins {
        if !c.origins.contains(origin) {
            c.origins.push(origin.clone());
        }
    }
    c.http_origins.extend(o.http_origins.iter().cloned());
    Ok(c)
}
