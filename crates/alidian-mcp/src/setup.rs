//! A double-click on alidian-mcp. Agents start it through pipes and talk MCP;
//! a person who double-clicks it gets a console window instead. Started with
//! no arguments in a console, it greets them, asks once, copies itself to a
//! place it can stay (this user's programs folder) and sets up every agent
//! it finds, then says what to do next.

use crate::install::{install, Env};
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Started by a person: no arguments, and its input is a console, not an agent's pipe.
pub fn double_clicked(args: &[String], input_is_console: bool) -> bool {
    args.is_empty() && input_is_console
}

/// Where the program stays: `%LOCALAPPDATA%\Programs\alidian-mcp` on Windows,
/// `~/.local/bin` elsewhere.
pub fn lasting_place(windows: bool, local_app_data: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    if windows {
        local_app_data.map(|l| l.join("Programs").join("alidian-mcp").join("alidian-mcp.exe"))
    } else {
        home.map(|h| h.join(".local").join("bin").join("alidian-mcp"))
    }
}

/// Copy the program to its place (its folder made); false when it runs from
/// there already. An older copy an agent is running is moved aside first
/// (Windows lets a running program be renamed, not replaced).
pub fn place_program(from: &Path, to: &Path) -> Result<bool, String> {
    if let (Ok(a), Ok(b)) = (fs::canonicalize(from), fs::canonicalize(to)) {
        if a == b {
            return Ok(false);
        }
    }
    let failed = |e: std::io::Error| format!("{} could not be written: {e}", to.display());
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir).map_err(failed)?;
    }
    match fs::copy(from, to) {
        Ok(_) => Ok(true),
        Err(_) if to.exists() => {
            let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let aside = to.with_file_name(format!("{name}.old"));
            let _ = fs::remove_file(&aside);
            fs::rename(to, &aside).map_err(failed)?;
            fs::copy(from, to).map(|_| true).map_err(failed)
        }
        Err(e) => Err(failed(e)),
    }
}

/// The greeting a double-click gets: asks, sets up, says what is next, and
/// waits for Enter so the window can be read. `env_for` makes the setup's
/// view of this computer for the program at a path.
pub fn welcome<'a>(input: &mut impl BufRead, out: &mut impl Write, env_for: impl Fn(PathBuf) -> Env<'a>, from: &Path, to: Option<PathBuf>) -> i32 {
    let mut line = String::new();
    let _ = writeln!(out, "alidian-mcp {}: the link between AI agents and the Alidian tab open in your browser.", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(out, "Agents start this program themselves; it needs no window of its own.");
    let _ = writeln!(out);
    let _ = write!(out, "Set it up for the AI agents on this computer (Claude Code, Antigravity, Cursor, VS Code, Gemini CLI, Codex)? [Y/n] ");
    let _ = out.flush();
    let _ = input.read_line(&mut line);
    let yes = matches!(line.trim().chars().next(), None | Some('y' | 'Y'));
    let _ = writeln!(out);
    if yes {
        let mut target = to.unwrap_or_else(|| from.to_path_buf());
        match place_program(from, &target) {
            Ok(true) => {
                let _ = writeln!(out, "Copied to {}: it stays there, and the file you downloaded can be deleted.", target.display());
            }
            Ok(false) => {}
            Err(why) => {
                let _ = writeln!(out, "It could not be copied to its place ({why}): this copy is set up instead, so keep it where it is.");
                target = from.to_path_buf();
            }
        }
        for o in install(&env_for(target), &[]) {
            let _ = writeln!(out, "  {}: {}", o.agent, o.said);
        }
        let _ = writeln!(out);
        let _ = writeln!(out, "Next: open Alidian (https://alidian.vercel.app), press Let an AI agent work here, and ask your agent to work in Alidian.");
        let _ = writeln!(out, "An agent that was already open needs a restart to see alidian.");
    } else {
        let _ = writeln!(out, "Nothing was changed. To set it up later, run: alidian-mcp install");
    }
    let _ = writeln!(out);
    let _ = write!(out, "Press Enter to close.");
    let _ = out.flush();
    line.clear();
    let _ = input.read_line(&mut line);
    0
}
