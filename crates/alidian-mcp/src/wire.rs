//! What travels between `alidian-mcp` and the Alidian tab, and between two
//! `alidian-mcp`s. Text frames are JSON; binary frames carry file bytes as
//! `[u32 call][u32 seq][bytes]`, little endian.
//!
//! To the page: `{"id", "agent", "tool", "args"}` a call; `{"id", "cancel":
//! true}`; `{"tick": 1}` while the tab is hidden; `{"agents": [names]}`;
//! `{"busy": text}` to a second tab. From the page: `{"hello": {"version",
//! "protocol", "tab"}}`; `{"hidden": bool}`; `{"id", "progress", "note"}`; `{"id",
//! "send": true}` (send the call's files now); `{"id", "got": seq}` a chunk
//! taken; `{"id", "reply": {...}}` the engine's reply, after any bytes it
//! sends back as binary frames.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::Notify;

/// The version of this wire; a tab speaking another is told so.
pub const PROTOCOL: u64 = 1;
/// File bytes go in chunks of this size.
pub const CHUNK: usize = 1 << 20;
/// Chunks sent ahead of the page's acknowledgements at most.
pub const AHEAD: u32 = 32;
/// The largest message taken from the page or a peer.
pub const MOST_MESSAGE: usize = 64 << 20;
/// Bytes a page may send back for one call (an export).
pub const MOST_BACK: u64 = 8 << 30;

/// A binary frame.
pub fn frame(id: u32, seq: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + bytes.len());
    out.extend_from_slice(&id.to_le_bytes());
    out.extend_from_slice(&seq.to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

/// A binary frame's call, sequence number and bytes.
pub fn unframe(b: &[u8]) -> Option<(u32, u32, &[u8])> {
    let id = u32::from_le_bytes(b.get(0..4)?.try_into().ok()?);
    let seq = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?);
    Some((id, seq, b.get(8..)?))
}

/// A switch a call watches: set, the call ends.
#[derive(Clone, Default)]
pub struct Cancel(Arc<(AtomicBool, Notify)>);

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    pub fn cancel(&self) {
        self.0 .0.store(true, Ordering::SeqCst);
        self.0 .1.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0 .0.load(Ordering::SeqCst)
    }

    pub async fn cancelled(&self) {
        loop {
            let notified = self.0 .1.notified();
            if self.is_cancelled() {
                return;
            }
            notified.await;
        }
    }
}

/// Told how far a call has come, 0 to 1, with a line of text.
pub type Progress = Arc<dyn Fn(f64, &str) + Send + Sync>;

pub fn no_progress() -> Progress {
    Arc::new(|_, _| {})
}

/// A call for the engine, from an agent: the tool, its arguments, and the
/// files (path, size) to hand to the page with it.
#[derive(Clone, Debug)]
pub struct Call {
    pub agent: String,
    /// Which connection made it, in this program (its MCP session): with the
    /// hub's number for the program, the page tells agents apart by it, not
    /// by the name they give (two Claude sessions both say "claude-code").
    pub who: String,
    pub tool: String,
    pub args: Value,
    pub files: Vec<(PathBuf, u64)>,
}

/// The engine's reply, and the bytes the page sent back with it, kept in a
/// file of the program's folder.
#[derive(Clone, Debug)]
pub struct Reply {
    pub value: Value,
    pub file: Option<PathBuf>,
}

/// The Alidian tab connected.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct PageInfo {
    pub version: String,
    pub protocol: u64,
    pub hidden: bool,
    /// The page load's own id: another means another tab (or the tab
    /// reloaded), whose project may not be the one an agent worked on.
    #[serde(default)]
    pub tab: String,
}

pub const TAB_CHANGED: &str = "A different Alidian tab is connected now (the one you worked in closed, reloaded or let agents go): its project may not be the one you were working on. Call alidian_status to see it, then go on; this call was not carried out.";

pub const NO_PAGE: &str = "No Alidian tab is connected: open Alidian, and switch on Allow agents in its Agents panel.";
pub const PAGE_LOST: &str = "The Alidian tab closed, or switched agents off, while the call ran.";
pub const HUB_LOST: &str = "The alidian-mcp that holds the tab's connection stopped while the call ran; try again.";
pub const CANCELLED: &str = "Cancelled.";
