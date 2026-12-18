//! The Model Context Protocol, as a tools server needs it: JSON-RPC 2.0 with
//! initialize (the version negotiated), ping, tools (listed and called,
//! concurrently, with progress and cancellation), prompts, and empty
//! resource lists. A tool's failure is a result marked as an error, never a
//! protocol error, so the agent reads Alidian's own words.

use crate::wire::{Cancel, Progress};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Protocol versions understood, newest first.
pub const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub enum Content {
    Text(String),
    Image { png: Vec<u8> },
}

impl Content {
    fn to_json(&self) -> Value {
        match self {
            Content::Text(text) => json!({ "type": "text", "text": text }),
            Content::Image { png } => json!({ "type": "image", "data": base64::engine::general_purpose::STANDARD.encode(png), "mimeType": "image/png" }),
        }
    }
}

/// What a tool call is given besides its arguments.
pub struct Ctx {
    /// The agent's name, as its client gave it.
    pub client: String,
    /// Its MCP session's number in this program: one agent connection.
    pub session: u64,
    pub progress: Progress,
    pub cancel: Cancel,
}

pub type ToolFuture<'a> = Pin<Box<dyn Future<Output = Result<Vec<Content>, String>> + Send + 'a>>;

/// The tools a server offers.
pub trait Tools: Send + Sync {
    /// Each tool: `{"name", "description", "inputSchema"}`.
    fn list(&self) -> Value;
    fn instructions(&self) -> String;
    fn prompts(&self) -> Value;
    fn prompt(&self, name: &str, args: &Value) -> Result<Value, String>;
    fn call<'a>(&'a self, name: &'a str, args: Value, ctx: Ctx) -> ToolFuture<'a>;
    /// The client said who it is.
    fn client_named(&self, _name: &str) {}
}

/// One client's connection: who it is, and its calls running.
#[derive(Default)]
pub struct McpSession {
    client: Mutex<String>,
    running: Mutex<HashMap<String, Cancel>>,
    /// This connection's own number in the program.
    id: u64,
}

/// Sessions made so far in this program.
static SESSIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl McpSession {
    pub fn new() -> Arc<McpSession> {
        Arc::new(McpSession { id: SESSIONS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1, ..McpSession::default() })
    }

    /// This connection's own number in the program.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Cancel a call still running, by its request id written as JSON.
    pub fn cancel(&self, key: &str) {
        if let Some(cancel) = self.running.lock().ok().and_then(|r| r.get(key).cloned()) {
            cancel.cancel();
        }
    }

    pub fn client(&self) -> String {
        self.client.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

pub struct Server {
    tools: Arc<dyn Tools>,
}

fn answer(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

pub fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

impl Server {
    pub fn new(tools: Arc<dyn Tools>) -> Server {
        Server { tools }
    }

    /// One message in; answers and notifications go out through `out`.
    /// Tool calls run on their own, so a long one does not hold the rest.
    pub async fn handle(&self, session: &Arc<McpSession>, message: Value, out: mpsc::UnboundedSender<Value>) {
        if message.is_array() {
            let _ = out.send(error(&Value::Null, -32600, "Batches are not supported: send one message at a time."));
            return;
        }
        let method = message.get("method").and_then(Value::as_str).unwrap_or("").to_string();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = message.get("id").cloned().filter(|id| !id.is_null()) else {
            // A notification: no answer.
            if method == "notifications/cancelled" {
                let key = params.get("requestId").map(Value::to_string).unwrap_or_default();
                if let Some(cancel) = session.running.lock().ok().and_then(|r| r.get(&key).cloned()) {
                    cancel.cancel();
                }
            }
            return;
        };
        let reply = match method.as_str() {
            "initialize" => {
                let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
                let version = VERSIONS.iter().find(|v| **v == asked).copied().unwrap_or(VERSIONS[0]);
                let name = params.get("clientInfo").and_then(|c| c.get("name")).and_then(Value::as_str).unwrap_or("").chars().take(40).collect::<String>();
                if let Ok(mut c) = session.client.lock() {
                    c.clone_from(&name);
                }
                if !name.is_empty() {
                    self.tools.client_named(&name);
                }
                answer(
                    &id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": { "tools": { "listChanged": false }, "prompts": { "listChanged": false } },
                        "serverInfo": { "name": "alidian-mcp", "title": "Alidian", "version": env!("CARGO_PKG_VERSION") },
                        "instructions": self.tools.instructions(),
                    }),
                )
            }
            "ping" => answer(&id, json!({})),
            "tools/list" => answer(&id, json!({ "tools": self.tools.list() })),
            "prompts/list" => answer(&id, json!({ "prompts": self.tools.prompts() })),
            "prompts/get" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                match self.tools.prompt(name, params.get("arguments").unwrap_or(&Value::Null)) {
                    Ok(prompt) => answer(&id, prompt),
                    Err(why) => error(&id, -32602, &why),
                }
            }
            "resources/list" => answer(&id, json!({ "resources": [] })),
            "resources/templates/list" => answer(&id, json!({ "resourceTemplates": [] })),
            "logging/setLevel" => answer(&id, json!({})),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("").to_string();
                // An unknown tool is the tools' own to refuse, so they can list the tools.
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let token = params.get("_meta").and_then(|m| m.get("progressToken")).cloned();
                let cancel = Cancel::new();
                let key = id.to_string();
                if let Ok(mut running) = session.running.lock() {
                    running.insert(key.clone(), cancel.clone());
                }
                let progress: Progress = {
                    let out = out.clone();
                    // Progress only ever goes up (MCP requires it): a value not
                    // above the last said is not sent.
                    let last = std::sync::Mutex::new(f64::NEG_INFINITY);
                    Arc::new(move |value: f64, note: &str| {
                        let Some(token) = &token else { return };
                        let mut last = last.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if value > *last {
                            *last = value;
                            let _ = out.send(json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progressToken": token, "progress": value, "total": 1.0, "message": note } }));
                        }
                    })
                };
                let ctx = Ctx { client: session.client(), session: session.id(), progress, cancel };
                let tools = self.tools.clone();
                let session = session.clone();
                tokio::spawn(async move {
                    let result = tools.call(&name, args, ctx).await;
                    if let Ok(mut running) = session.running.lock() {
                        running.remove(&key);
                    }
                    let reply = match result {
                        Ok(content) => answer(&id, json!({ "content": content.iter().map(Content::to_json).collect::<Vec<_>>(), "isError": false })),
                        Err(why) => answer(&id, json!({ "content": [{ "type": "text", "text": why }], "isError": true })),
                    };
                    let _ = out.send(reply);
                });
                return;
            }
            "" => error(&id, -32600, "A request names its \"method\"."),
            other => error(&id, -32601, &format!("There is no method \"{other}\".")),
        };
        let _ = out.send(reply);
    }
}
