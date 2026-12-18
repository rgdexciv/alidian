//! The MCP protocol: initialize with version negotiation, tools listed and
//! called (a tool's failure is a result marked as an error), progress and
//! cancellation, prompts, ping; over stdio, one JSON message a line.

use alidian_mcp::mcp::{Content, Ctx, McpSession, Server, Tools};
use alidian_mcp::stdio::serve_lines;
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// Tools for the tests: echo, fail, picture, slow (progress then waits), named.
#[derive(Default)]
struct Fake {
    named: Mutex<Vec<String>>,
}

impl Tools for Fake {
    fn list(&self) -> Value {
        json!([
            { "name": "echo", "description": "Says it back.", "inputSchema": { "type": "object", "properties": { "say": { "type": "string" } }, "additionalProperties": false } },
            { "name": "fail", "description": "Fails.", "inputSchema": { "type": "object" } },
        ])
    }
    fn instructions(&self) -> String {
        "Use echo.".into()
    }
    fn prompts(&self) -> Value {
        json!([{ "name": "topo_survey", "description": "A survey.", "arguments": [{ "name": "file", "required": true }] }])
    }
    fn prompt(&self, name: &str, args: &Value) -> Result<Value, String> {
        match name {
            "topo_survey" => Ok(json!({ "description": "A survey.", "messages": [{ "role": "user", "content": { "type": "text", "text": format!("Survey {}", args["file"].as_str().unwrap_or("?")) } }] })),
            _ => Err(format!("There is no prompt {name}.")),
        }
    }
    fn client_named(&self, name: &str) {
        self.named.lock().unwrap().push(name.to_string());
    }
    fn call<'a>(&'a self, name: &'a str, args: Value, ctx: Ctx) -> Pin<Box<dyn Future<Output = Result<Vec<Content>, String>> + Send + 'a>> {
        Box::pin(async move {
            match name {
                "echo" => Ok(vec![Content::Text(args["say"].as_str().unwrap_or("").to_string())]),
                "fail" => Err("It went wrong.".into()),
                "picture" => Ok(vec![Content::Text("A picture.".into()), Content::Image { png: b"\x89PNG".to_vec() }]),
                "phases" => {
                    (ctx.progress)(0.5, "Sending");
                    (ctx.progress)(0.2, "Reading");
                    (ctx.progress)(0.7, "Reading more");
                    Ok(vec![Content::Text("done".into())])
                }
                "slow" => {
                    (ctx.progress)(0.25, "A quarter");
                    (ctx.progress)(0.5, "Half");
                    tokio::select! {
                        () = ctx.cancel.cancelled() => Err("Cancelled.".into()),
                        () = tokio::time::sleep(Duration::from_secs(30)) => Ok(vec![Content::Text("done".into())]),
                    }
                }
                _ => Err(format!("unknown {name}")),
            }
        })
    }
}

struct Wire {
    server: Arc<Server>,
    session: Arc<McpSession>,
    out: mpsc::UnboundedReceiver<Value>,
    tx: mpsc::UnboundedSender<Value>,
}

impl Wire {
    fn new() -> (Wire, Arc<Fake>) {
        let fake = Arc::new(Fake::default());
        let (tx, out) = mpsc::unbounded_channel();
        (Wire { server: Arc::new(Server::new(fake.clone())), session: McpSession::new(), out, tx }, fake)
    }
    async fn send(&mut self, v: Value) {
        self.server.handle(&self.session, v, self.tx.clone()).await;
    }
    async fn next(&mut self) -> Value {
        tokio::time::timeout(Duration::from_secs(5), self.out.recv()).await.expect("an answer comes").unwrap()
    }
    async fn ask(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).await;
        loop {
            let v = self.next().await;
            if v["id"] == id {
                return v;
            }
        }
    }
}

#[tokio::test]
async fn initialize_negotiates_the_version() {
    for version in ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"] {
        let (mut w, _) = Wire::new();
        let r = w.ask(1, "initialize", json!({ "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "claude-code", "version": "2.1" } })).await;
        assert_eq!(r["jsonrpc"], "2.0");
        assert_eq!(r["result"]["protocolVersion"], version);
        assert_eq!(r["result"]["serverInfo"]["name"], "alidian-mcp");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        assert!(r["result"]["capabilities"]["prompts"].is_object());
        assert_eq!(r["result"]["instructions"], "Use echo.");
    }
    let (mut w, fake) = Wire::new();
    let r = w.ask(1, "initialize", json!({ "protocolVersion": "2099-01-01", "capabilities": {}, "clientInfo": { "name": "agy" } })).await;
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25", "an unknown version gets the newest");
    assert_eq!(fake.named.lock().unwrap().clone(), ["agy"], "the client's name reaches the tools");
}

#[tokio::test]
async fn tools_are_listed_with_schemas() {
    let (mut w, _) = Wire::new();
    let r = w.ask(2, "tools/list", json!({})).await;
    let tools = r["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
}

#[tokio::test]
async fn a_tool_call_answers_with_content() {
    let (mut w, _) = Wire::new();
    let r = w.ask(3, "tools/call", json!({ "name": "echo", "arguments": { "say": "hello" } })).await;
    assert_eq!(r["result"]["content"], json!([{ "type": "text", "text": "hello" }]));
    assert_eq!(r["result"]["isError"], false);
    let r = w.ask(4, "tools/call", json!({ "name": "picture", "arguments": {} })).await;
    assert_eq!(r["result"]["content"][1]["type"], "image");
    assert_eq!(r["result"]["content"][1]["mimeType"], "image/png");
    assert_eq!(r["result"]["content"][1]["data"], "iVBORw==");
}

#[tokio::test]
async fn a_failed_tool_is_an_error_result() {
    let (mut w, _) = Wire::new();
    let r = w.ask(5, "tools/call", json!({ "name": "fail", "arguments": {} })).await;
    assert!(r.get("error").is_none());
    assert_eq!(r["result"]["isError"], true);
    assert_eq!(r["result"]["content"][0]["text"], "It went wrong.");
}

#[tokio::test]
async fn an_unknown_method_is_32601_and_a_notification_gets_no_answer() {
    let (mut w, _) = Wire::new();
    let r = w.ask(6, "sampling/fly", json!({})).await;
    assert_eq!(r["error"]["code"], -32601);
    w.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
    w.send(json!({ "jsonrpc": "2.0", "method": "notifications/whatever" })).await;
    assert!(tokio::time::timeout(Duration::from_millis(200), w.out.recv()).await.is_err(), "notifications get no answer");
    let r = w.ask(7, "resources/list", json!({})).await;
    assert_eq!(r["result"]["resources"], json!([]));
}

#[tokio::test]
async fn ping_answers_and_requests_before_initialize_are_answered() {
    let (mut w, _) = Wire::new();
    let r = w.ask(8, "ping", json!({})).await;
    assert_eq!(r["result"], json!({}));
    let r = w.ask(9, "tools/call", json!({ "name": "echo", "arguments": { "say": "early" } })).await;
    assert_eq!(r["result"]["content"][0]["text"], "early");
}

#[tokio::test]
async fn prompts_are_listed_and_given() {
    let (mut w, _) = Wire::new();
    let r = w.ask(10, "prompts/list", json!({})).await;
    assert_eq!(r["result"]["prompts"][0]["name"], "topo_survey");
    let r = w.ask(11, "prompts/get", json!({ "name": "topo_survey", "arguments": { "file": "site.las" } })).await;
    assert_eq!(r["result"]["messages"][0]["content"]["text"], "Survey site.las");
    let r = w.ask(12, "prompts/get", json!({ "name": "nope" })).await;
    assert_eq!(r["error"]["code"], -32602);
}

#[tokio::test]
async fn progress_notifications_carry_the_token_and_come_first_and_cancel_stops_a_call() {
    let (mut w, _) = Wire::new();
    w.send(json!({ "jsonrpc": "2.0", "id": 20, "method": "tools/call", "params": { "name": "slow", "arguments": {}, "_meta": { "progressToken": "tok-1" } } })).await;
    let first = w.next().await;
    assert_eq!(first["method"], "notifications/progress");
    assert_eq!(first["params"]["progressToken"], "tok-1");
    assert_eq!(first["params"]["progress"], 0.25);
    assert_eq!(first["params"]["total"], 1.0);
    assert_eq!(first["params"]["message"], "A quarter");
    let second = w.next().await;
    assert_eq!(second["params"]["progress"], 0.5);
    w.send(json!({ "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": 20, "reason": "user" } })).await;
    let end = w.next().await;
    assert_eq!(end["id"], 20);
    assert_eq!(end["result"]["isError"], true);
    assert_eq!(end["result"]["content"][0]["text"], "Cancelled.");
    // Without a token there are no progress notifications.
    w.send(json!({ "jsonrpc": "2.0", "id": 21, "method": "tools/call", "params": { "name": "echo", "arguments": { "say": "x" } } })).await;
    assert_eq!(w.next().await["id"], 21);
}

async fn next<R: tokio::io::AsyncBufRead + Unpin>(lines: &mut tokio::io::Lines<R>) -> Value {
    let line = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await.unwrap().unwrap().unwrap();
    serde_json::from_str::<Value>(&line).unwrap()
}

#[tokio::test]
async fn stdio_reads_lines_and_writes_lines() {
    let fake = Arc::new(Fake::default());
    let server = Arc::new(Server::new(fake));
    let (client, server_side) = tokio::io::duplex(1 << 20);
    let (read, write) = tokio::io::split(server_side);
    tokio::spawn(serve_lines(server, read, write));
    let (client_read, mut client_write) = tokio::io::split(client);
    let mut lines = BufReader::new(client_read).lines();
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n").await.unwrap();
    assert_eq!(next(&mut lines).await["id"], 1);
    client_write.write_all(b"{ this is not json\n").await.unwrap();
    let bad = next(&mut lines).await;
    assert_eq!(bad["error"]["code"], -32700);
    assert!(bad["id"].is_null());
    client_write.write_all(b"[{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}]\n").await.unwrap();
    assert_eq!(next(&mut lines).await["error"]["code"], -32600, "a batch is refused cleanly");
    // A line too long is refused, and the server carries on.
    let long = vec![b'x'; 65 << 20];
    client_write.write_all(&long).await.unwrap();
    client_write.write_all(b"\n").await.unwrap();
    assert_eq!(next(&mut lines).await["error"]["code"], -32700);
    client_write.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n").await.unwrap();
    assert_eq!(next(&mut lines).await["id"], 3);
}

#[tokio::test]
async fn progress_only_ever_goes_up() {
    let (mut w, _) = Wire::new();
    w.send(json!({ "jsonrpc": "2.0", "id": 30, "method": "tools/call", "params": { "name": "phases", "arguments": {}, "_meta": { "progressToken": 7 } } })).await;
    let mut said = Vec::new();
    loop {
        let v = w.next().await;
        if v["id"] == 30 {
            break;
        }
        said.push(v["params"]["progress"].as_f64().unwrap());
    }
    assert_eq!(said, vec![0.5, 0.7], "a value below the last is not sent");
}
