//! MCP over Streamable HTTP, for web agents (ChatGPT and others) reached
//! through a tunnel the user starts. It listens only on 127.0.0.1, at a
//! secret path; a browser site is refused unless the user allowed it;
//! sessions start at initialize; a tool call carrying a progress token
//! answers as server-sent events, everything else as plain JSON.

use crate::config::Config;
use crate::mcp::{error, McpSession, Server};
use crate::wire::MOST_MESSAGE;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::Router;
use serde_json::Value;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Sessions kept at most; the oldest goes first.
const MOST_SESSIONS: usize = 64;

struct Http {
    server: Arc<Server>,
    config: Arc<Config>,
    sessions: Mutex<Vec<(String, Arc<McpSession>)>>,
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn json_response(status: StatusCode, v: &Value) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], v.to_string()).into_response()
}

/// Cancels a call when dropped before its answer went out: a client that
/// hangs up (its request's answer, or its stream of events, dropped) ends
/// what it asked for.
struct Abandon {
    session: Arc<McpSession>,
    key: String,
    armed: bool,
}

impl Drop for Abandon {
    fn drop(&mut self) {
        if self.armed {
            self.session.cancel(&self.key);
        }
    }
}

fn new_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Serve MCP over HTTP on `config.http_port` (0 for any); the address comes back.
pub async fn serve_http(server: Arc<Server>, config: Arc<Config>) -> Result<SocketAddr, String> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", config.http_port)).await.map_err(|e| format!("Port {} could not be used for HTTP: {e}.", config.http_port))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let state = Arc::new(Http { server, config, sessions: Mutex::new(Vec::new()) });
    let app = Router::new()
        .route("/mcp/{secret}", post(on_post).get(on_get).delete(on_delete))
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(DefaultBodyLimit::max(MOST_MESSAGE))
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(addr)
}

impl Http {
    fn admitted(&self, secret: &str, headers: &HeaderMap) -> Result<(), StatusCode> {
        if !same(secret, &self.config.secret) {
            return Err(StatusCode::NOT_FOUND);
        }
        if let Some(origin) = headers.get(header::ORIGIN).and_then(|o| o.to_str().ok()) {
            if !self.config.http_origins.iter().any(|o| o == origin) {
                return Err(StatusCode::FORBIDDEN);
            }
        }
        Ok(())
    }

    fn session(&self, headers: &HeaderMap) -> Result<Arc<McpSession>, StatusCode> {
        let id = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()).ok_or(StatusCode::BAD_REQUEST)?;
        let sessions = self.sessions.lock().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        sessions.iter().find(|(k, _)| same(k, id)).map(|(_, s)| s.clone()).ok_or(StatusCode::NOT_FOUND)
    }
}

async fn on_post(State(h): State<Arc<Http>>, Path(secret): Path<String>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(status) = h.admitted(&secret, &headers) {
        return status.into_response();
    }
    let message: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return json_response(StatusCode::BAD_REQUEST, &error(&Value::Null, -32700, &format!("The message is not JSON: {e}."))),
    };
    if message.is_array() {
        return json_response(StatusCode::BAD_REQUEST, &error(&Value::Null, -32600, "Batches are not supported: send one message at a time."));
    }
    let method = message.get("method").and_then(Value::as_str).unwrap_or("").to_string();
    let id = message.get("id").cloned().filter(|i| !i.is_null());
    let (session, new_session) = if method == "initialize" {
        let made = (new_id(), McpSession::new());
        if let Ok(mut sessions) = h.sessions.lock() {
            sessions.push(made.clone());
            let extra = sessions.len().saturating_sub(MOST_SESSIONS);
            sessions.drain(..extra);
        }
        (made.1, Some(made.0))
    } else {
        match h.session(&headers) {
            Ok(s) => (s, None),
            Err(status) => return status.into_response(),
        }
    };
    let (tx, mut rx) = mpsc::unbounded_channel::<Value>();
    h.server.handle(&session, message.clone(), tx.clone()).await;
    drop(tx);
    // A notification, or the client's answer to a request: taken, nothing to say.
    let Some(id) = id.filter(|_| !method.is_empty()) else {
        return StatusCode::ACCEPTED.into_response();
    };
    let streams = method == "tools/call" && message.get("params").and_then(|p| p.get("_meta")).and_then(|m| m.get("progressToken")).is_some();
    let mut abandon = Abandon { session: session.clone(), key: id.to_string(), armed: method == "tools/call" };
    let mut response = if streams {
        let events = futures_util::stream::unfold((rx, abandon, id.clone()), |(mut rx, mut abandon, id)| async move {
            let v = rx.recv().await?;
            if v.get("id") == Some(&id) {
                abandon.armed = false;
            }
            Some((Ok::<Bytes, Infallible>(Bytes::from(format!("data: {v}\n\n"))), (rx, abandon, id)))
        });
        let mut r = Body::from_stream(events).into_response();
        r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
        r.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        r
    } else {
        let mut answer = None;
        while let Some(v) = rx.recv().await {
            if v.get("id") == Some(&id) {
                answer = Some(v);
                break;
            }
        }
        abandon.armed = false;
        match answer {
            Some(v) => json_response(StatusCode::OK, &v),
            None => json_response(StatusCode::INTERNAL_SERVER_ERROR, &error(&id, -32603, "The request was not answered.")),
        }
    };
    if let Some(sid) = new_session.and_then(|s| HeaderValue::from_str(&s).ok()) {
        response.headers_mut().insert("mcp-session-id", sid);
    }
    response
}

async fn on_get(State(h): State<Arc<Http>>, Path(secret): Path<String>, headers: HeaderMap) -> Response {
    if let Err(status) = h.admitted(&secret, &headers) {
        return status.into_response();
    }
    (StatusCode::METHOD_NOT_ALLOWED, [(header::ALLOW, "POST, DELETE")]).into_response()
}

async fn on_delete(State(h): State<Arc<Http>>, Path(secret): Path<String>, headers: HeaderMap) -> Response {
    if let Err(status) = h.admitted(&secret, &headers) {
        return status.into_response();
    }
    let Some(id) = headers.get("mcp-session-id").and_then(|v| v.to_str().ok()).map(str::to_string) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let removed = h.sessions.lock().map(|mut s| {
        let before = s.len();
        s.retain(|(k, _)| !same(k, &id));
        before != s.len()
    });
    match removed {
        Ok(true) => StatusCode::OK.into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
