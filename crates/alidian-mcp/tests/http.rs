//! MCP over Streamable HTTP, for web agents reached through a tunnel the user
//! starts: a secret path, no browser sites unless allowed, sessions,
//! progress as server-sent events, plain JSON otherwise.

use alidian_mcp::config::Config;
use alidian_mcp::http::serve_http;
use alidian_mcp::mcp::{Content, Ctx, Server, ToolFuture, Tools};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Calls of the "wait" tool that were cancelled.
static CANCELLED: AtomicUsize = AtomicUsize::new(0);
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Fake;

impl Tools for Fake {
    fn list(&self) -> Value {
        json!([{ "name": "slow", "description": "Reports progress.", "inputSchema": { "type": "object" } }])
    }
    fn instructions(&self) -> String {
        String::new()
    }
    fn prompts(&self) -> Value {
        json!([])
    }
    fn prompt(&self, _: &str, _: &Value) -> Result<Value, String> {
        Err("none".into())
    }
    fn call<'a>(&'a self, name: &'a str, _: Value, ctx: Ctx) -> ToolFuture<'a> {
        Box::pin(async move {
            if name == "wait" {
                // Runs until cancelled, saying how far it is now and then.
                for i in 0..300 {
                    (ctx.progress)(f64::from(i) / 300.0, "Waiting");
                    tokio::select! {
                        () = ctx.cancel.cancelled() => {
                            CANCELLED.fetch_add(1, Ordering::SeqCst);
                            return Err("Cancelled.".into());
                        }
                        () = tokio::time::sleep(Duration::from_millis(100)) => {}
                    }
                }
                return Ok(vec![Content::Text("late".into())]);
            }
            (ctx.progress)(0.5, "Half");
            tokio::time::sleep(Duration::from_millis(100)).await;
            Ok(vec![Content::Text("done".into())])
        })
    }
}

async fn start(name: &str) -> (SocketAddr, String) {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-http-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut c = Config::load(Some(dir), &[]).unwrap();
    c.http_port = 0;
    let secret = c.secret.clone();
    let addr = serve_http(Arc::new(Server::new(Arc::new(Fake))), Arc::new(c)).await.unwrap();
    (addr, secret)
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Answer {
    fn header(&self, name: &str) -> Option<String> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
    }
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("{e}: {}", self.body))
    }
}

/// One HTTP/1.1 request, read to the end.
async fn request(addr: SocketAddr, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\nContent-Length: {}\r\n", addr.port(), body.len());
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes()).await.unwrap();
    let _ = s.write_all(body).await;
    let mut raw = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(10), s.read_to_end(&mut raw)).await;
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let mut lines = head.lines();
    let status = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse().ok()).unwrap_or(0);
    let headers = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect::<Vec<_>>();
    let chunked = headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("transfer-encoding") && v.contains("chunked"));
    let body = if chunked { dechunk(body) } else { body.to_string() };
    Answer { status, headers, body }
}

fn dechunk(mut s: &str) -> String {
    let mut out = String::new();
    while let Some((size, rest)) = s.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.trim(), 16) else { break };
        if n == 0 || rest.len() < n {
            break;
        }
        out.push_str(&rest[..n]);
        s = rest[n..].trim_start_matches("\r\n");
    }
    out
}

async fn post(addr: SocketAddr, path: &str, session: Option<&str>, message: Value) -> Answer {
    let mut headers = vec![("Content-Type", "application/json"), ("Accept", "application/json, text/event-stream")];
    if let Some(s) = session {
        headers.push(("Mcp-Session-Id", s));
    }
    request(addr, "POST", path, &headers, message.to_string().as_bytes()).await
}

async fn session(addr: SocketAddr, path: &str) -> String {
    let a = post(addr, path, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "chatgpt" } } })).await;
    assert_eq!(a.status, 200, "{}", a.body);
    assert_eq!(a.json()["result"]["protocolVersion"], "2025-06-18");
    a.header("mcp-session-id").expect("a session is given")
}

#[tokio::test]
async fn a_call_over_http_answers_json() {
    let (addr, secret) = start("json").await;
    let path = format!("/mcp/{secret}");
    let id = session(addr, &path).await;
    let a = post(addr, &path, Some(&id), json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).await;
    assert_eq!(a.status, 200);
    assert!(a.header("content-type").unwrap().starts_with("application/json"));
    assert_eq!(a.json()["result"]["tools"][0]["name"], "slow");
    // A call without a progress token answers in JSON too.
    let a = post(addr, &path, Some(&id), json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "slow", "arguments": {} } })).await;
    assert_eq!(a.json()["result"]["content"][0]["text"], "done");
}

#[tokio::test]
async fn progress_comes_as_events_then_the_answer() {
    let (addr, secret) = start("events").await;
    let path = format!("/mcp/{secret}");
    let id = session(addr, &path).await;
    let a = post(addr, &path, Some(&id), json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "slow", "arguments": {}, "_meta": { "progressToken": 9 } } })).await;
    assert_eq!(a.status, 200);
    assert!(a.header("content-type").unwrap().starts_with("text/event-stream"));
    let events: Vec<Value> = a.body.split("\n\n").filter_map(|e| e.strip_prefix("data: ")).map(|d| serde_json::from_str(d).unwrap()).collect();
    assert_eq!(events.len(), 2, "{}", a.body);
    assert_eq!(events[0]["method"], "notifications/progress");
    assert_eq!(events[0]["params"]["progressToken"], 9);
    assert_eq!(events[1]["id"], 4);
    assert_eq!(events[1]["result"]["content"][0]["text"], "done");
}

#[tokio::test]
async fn the_secret_path_is_needed() {
    let (addr, _) = start("secret").await;
    let a = post(addr, "/mcp/0000", None, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })).await;
    assert_eq!(a.status, 404);
    let a = post(addr, "/", None, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })).await;
    assert_eq!(a.status, 404);
}

#[tokio::test]
async fn a_browser_origin_is_refused() {
    let (addr, secret) = start("origin").await;
    let a = request(addr, "POST", &format!("/mcp/{secret}"), &[("Origin", "https://evil.example"), ("Content-Type", "application/json")], json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string().as_bytes()).await;
    assert_eq!(a.status, 403);
}

#[tokio::test]
async fn sessions_are_kept_and_ended() {
    let (addr, secret) = start("sessions").await;
    let path = format!("/mcp/{secret}");
    let a = post(addr, &path, Some("not-a-session"), json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })).await;
    assert_eq!(a.status, 404, "an unknown session is told to start again");
    let a = post(addr, &path, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" })).await;
    assert_eq!(a.status, 400, "a request after initialize needs its session");
    let id = session(addr, &path).await;
    assert_eq!(post(addr, &path, Some(&id), json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" })).await.status, 200);
    let a = request(addr, "DELETE", &path, &[("Mcp-Session-Id", &id)], b"").await;
    assert_eq!(a.status, 200);
    assert_eq!(post(addr, &path, Some(&id), json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" })).await.status, 404);
}

#[tokio::test]
async fn notifications_get_202_and_get_is_405() {
    let (addr, secret) = start("notify").await;
    let path = format!("/mcp/{secret}");
    let id = session(addr, &path).await;
    let a = post(addr, &path, Some(&id), json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
    assert_eq!(a.status, 202);
    assert!(a.body.is_empty());
    let a = request(addr, "GET", &path, &[("Mcp-Session-Id", &id)], b"").await;
    assert_eq!(a.status, 405);
}

#[tokio::test]
async fn too_large_is_413() {
    let (addr, secret) = start("large").await;
    let big = vec![b' '; (64 << 20) + 10];
    let a = request(addr, "POST", &format!("/mcp/{secret}"), &[("Content-Type", "application/json")], &big).await;
    assert_eq!(a.status, 413);
}

/// Send a request, then hang up before the answer.
async fn hang_up(addr: SocketAddr, path: &str, session: &str, message: Value) {
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    let body = message.to_string();
    let head = format!("POST {path} HTTP/1.1
Host: 127.0.0.1:{}
Content-Type: application/json
Accept: application/json, text/event-stream
Mcp-Session-Id: {session}
Content-Length: {}

", addr.port(), body.len());
    s.write_all(head.as_bytes()).await.unwrap();
    s.write_all(body.as_bytes()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(s);
}

async fn cancelled_reaches(n: usize) -> bool {
    for _ in 0..60 {
        if CANCELLED.load(Ordering::SeqCst) >= n {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn a_client_that_hangs_up_cancels_its_call() {
    let (addr, secret) = start("hangup").await;
    let path = format!("/mcp/{secret}");
    let id = session(addr, &path).await;
    hang_up(addr, &path, &id, json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "wait", "arguments": {} } })).await;
    assert!(cancelled_reaches(1).await, "a call answered in JSON is cancelled when its client hangs up");
    hang_up(addr, &path, &id, json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": { "name": "wait", "arguments": {}, "_meta": { "progressToken": "t" } } })).await;
    assert!(cancelled_reaches(2).await, "and one answered as events");
}
