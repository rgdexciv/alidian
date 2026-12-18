//! The link to the Alidian tab. One `alidian-mcp` on the computer holds the
//! local port the page connects to (the hub); any other started meanwhile
//! (another agent's) passes its calls through the hub (a peer). When the hub
//! stops, a peer takes the port and the page connects to it.
//!
//! The page's socket is accepted only from Alidian's own sites, a peer's only
//! with the secret of the program's folder, both only on 127.0.0.1.

use crate::config::Config;
use crate::wire::*;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, oneshot, watch, Notify};

/// A call the tab does not answer for this long fails.
pub const TIMEOUT: Duration = Duration::from_secs(120);
const BUSY: &str = "Another Alidian tab is connected to the agents. Switch agents off there, or close it; this tab connects when it is free.";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn text(v: &Value) -> Message {
    Message::Text(v.to_string().into())
}

enum Target {
    Local { done: oneshot::Sender<Result<Reply, String>>, progress: Progress },
    Peer { conn: u64, id: u32 },
}

struct Pending {
    target: Target,
    last: Instant,
    files: Vec<(PathBuf, u64)>,
    /// How many of the files' chunks the page has taken.
    acked: watch::Sender<u32>,
    /// Bytes the page sends back: the file they go to, and how many so far.
    back: Option<(PathBuf, std::fs::File, u64)>,
    /// The progress said last: what is said never goes below it.
    said: f64,
}

struct PageConn {
    conn: u64,
    tx: mpsc::UnboundedSender<Message>,
    info: PageInfo,
}

pub(crate) struct Hub {
    config: Arc<Config>,
    page: Mutex<Option<PageConn>>,
    calls: Mutex<HashMap<u32, Pending>>,
    next_call: AtomicU32,
    next_conn: AtomicU64,
    /// Who is connected: this program's own agent (0) and each peer's.
    names: Mutex<BTreeMap<u64, String>>,
    peers: Mutex<HashMap<u64, mpsc::UnboundedSender<Message>>>,
    closing: AtomicBool,
    /// Set when the hub stops: every connection it holds ends.
    quit: Cancel,
}

impl Hub {
    fn new(config: Arc<Config>, name: String) -> Arc<Hub> {
        let mut names = BTreeMap::new();
        names.insert(0, name);
        Arc::new(Hub { config, page: Mutex::new(None), calls: Mutex::new(HashMap::new()), next_call: AtomicU32::new(1), next_conn: AtomicU64::new(1), names: Mutex::new(names), peers: Mutex::new(HashMap::new()), closing: AtomicBool::new(false), quit: Cancel::new() })
    }

    fn send_page(&self, v: &Value) -> bool {
        lock(&self.page).as_ref().is_some_and(|p| p.tx.send(text(v)).is_ok())
    }

    fn page_info(&self) -> Option<PageInfo> {
        lock(&self.page).as_ref().map(|p| p.info.clone())
    }

    fn agents_changed(&self) {
        let names: Vec<String> = lock(&self.names).values().filter(|n| !n.is_empty()).cloned().collect();
        self.send_page(&json!({ "agents": names }));
    }

    /// Tell every peer about the tab.
    fn peers_page(&self) {
        let info = self.page_info();
        for tx in lock(&self.peers).values() {
            let _ = tx.send(text(&json!({ "page": info })));
        }
    }

    fn set_name(&self, conn: u64, name: String) {
        lock(&self.names).insert(conn, name);
        self.agents_changed();
    }

    /// Hand a call to the tab.
    fn begin(&self, call: Call, target: Target) -> Result<u32, String> {
        let page = lock(&self.page);
        let p = page.as_ref().ok_or(NO_PAGE)?;
        if p.info.protocol != 0 && p.info.protocol != PROTOCOL {
            return Err(format!("This Alidian tab speaks link protocol {}, alidian-mcp speaks {PROTOCOL}: update the one that is older (reload the tab, or download alidian-mcp again).", p.info.protocol));
        }
        let id = self.next_call.fetch_add(1, Ordering::SeqCst);
        let (acked, _) = watch::channel(0u32);
        // The program's number at the hub (0 for the hub itself) and its session's: one agent connection.
        let program = match &target {
            Target::Local { .. } => 0,
            Target::Peer { conn, .. } => *conn,
        };
        let who = format!("c{program}-{}", call.who.chars().filter(char::is_ascii_alphanumeric).take(20).collect::<String>());
        let message = json!({ "id": id, "agent": call.agent, "who": who, "tool": call.tool, "args": call.args });
        lock(&self.calls).insert(id, Pending { target, last: Instant::now(), files: call.files, acked, back: None, said: 0.0 });
        if p.tx.send(text(&message)).is_err() {
            drop(page);
            self.finish(id, Err(PAGE_LOST.into()));
        }
        Ok(id)
    }

    async fn call_local(&self, call: Call, progress: Progress, cancel: Cancel) -> Result<Reply, String> {
        let (done, rx) = oneshot::channel();
        let id = self.begin(call, Target::Local { done, progress })?;
        tokio::select! {
            r = rx => r.unwrap_or_else(|_| Err(PAGE_LOST.into())),
            () = cancel.cancelled() => {
                self.cancel_call(id, CANCELLED);
                Err(CANCELLED.into())
            }
        }
    }

    /// A call ends: its answer goes to whoever made it.
    fn finish(&self, id: u32, result: Result<Reply, String>) {
        let Some(p) = lock(&self.calls).remove(&id) else {
            return;
        };
        let result = match (result, p.back) {
            (Ok(mut reply), Some((path, file, _))) => {
                drop(file);
                reply.file = Some(path);
                Ok(reply)
            }
            (Err(why), Some((path, file, _))) => {
                drop(file);
                let _ = std::fs::remove_file(path);
                Err(why)
            }
            (r, None) => r,
        };
        match p.target {
            Target::Local { done, .. } => {
                let _ = done.send(result);
            }
            Target::Peer { conn, id } => {
                let message = match result {
                    Ok(reply) => json!({ "reply": { "id": id, "value": reply.value, "file": reply.file.map(|f| f.to_string_lossy().to_string()) } }),
                    Err(error) => json!({ "fail": { "id": id, "error": error } }),
                };
                if let Some(tx) = lock(&self.peers).get(&conn) {
                    let _ = tx.send(text(&message));
                }
            }
        }
    }

    fn cancel_call(&self, id: u32, why: &str) {
        if lock(&self.calls).contains_key(&id) {
            self.send_page(&json!({ "id": id, "cancel": true }));
            self.finish(id, Err(why.to_string()));
        }
    }

    fn fail_all(&self, why: &str) {
        let ids: Vec<u32> = lock(&self.calls).keys().copied().collect();
        for id in ids {
            self.finish(id, Err(why.to_string()));
        }
    }

    fn touch(&self, id: u32) {
        if let Some(p) = lock(&self.calls).get_mut(&id) {
            p.last = Instant::now();
        }
    }

    /// Say how far a call has come; a value below one already said is not said.
    fn progress(&self, id: u32, value: f64, note: &str) {
        let peer = {
            let mut calls = lock(&self.calls);
            let Some(p) = calls.get_mut(&id) else { return };
            p.last = Instant::now();
            if value.is_nan() || value < p.said {
                return;
            }
            p.said = value;
            match &p.target {
                Target::Local { progress, .. } => {
                    let progress = progress.clone();
                    drop(calls);
                    progress(value, note);
                    return;
                }
                Target::Peer { conn, id } => (*conn, *id),
            }
        };
        if let Some(tx) = lock(&self.peers).get(&peer.0) {
            let _ = tx.send(text(&json!({ "progress": { "id": peer.1, "value": value, "note": note } })));
        }
    }

    fn from_page_text(self: &Arc<Self>, t: &str) {
        let Ok(v) = serde_json::from_str::<Value>(t) else { return };
        if let Some(h) = v.get("hello") {
            if let Some(p) = lock(&self.page).as_mut() {
                p.info.version = h.get("version").and_then(Value::as_str).unwrap_or("").chars().take(40).collect();
                p.info.protocol = h.get("protocol").and_then(Value::as_u64).unwrap_or(0);
                p.info.tab = h.get("tab").and_then(Value::as_str).unwrap_or("").chars().take(64).collect();
            }
            self.peers_page();
            return;
        }
        if let Some(hidden) = v.get("hidden").and_then(Value::as_bool) {
            if let Some(p) = lock(&self.page).as_mut() {
                p.info.hidden = hidden;
            }
            self.peers_page();
            return;
        }
        let Some(id) = v.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) else { return };
        if let Some(reply) = v.get("reply") {
            self.finish(id, Ok(Reply { value: reply.clone(), file: None }));
        } else if v.get("send").and_then(Value::as_bool) == Some(true) {
            let hub = self.clone();
            tokio::spawn(async move { hub.stream_files(id).await });
        } else if let Some(seq) = v.get("got").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
            if let Some(p) = lock(&self.calls).get_mut(&id) {
                p.last = Instant::now();
                p.acked.send_modify(|a| *a = (*a).max(seq.saturating_add(1)));
            }
        } else if let Some(value) = v.get("progress").and_then(Value::as_f64) {
            // A call that sent files: sending was the first half, the page's work is the second.
            let sent_files = lock(&self.calls).get(&id).is_some_and(|p| !p.files.is_empty());
            let value = if sent_files { 0.5 + value.clamp(0.0, 1.0) / 2.0 } else { value };
            self.progress(id, value, v.get("note").and_then(Value::as_str).unwrap_or(""));
        }
    }

    /// Bytes the page sends back for a call, kept in a file of the program's folder.
    fn from_page_bytes(&self, b: &[u8]) {
        let Some((id, _, bytes)) = unframe(b) else { return };
        let mut too_many = false;
        {
            let mut calls = lock(&self.calls);
            let Some(p) = calls.get_mut(&id) else { return };
            p.last = Instant::now();
            if p.back.is_none() {
                let dir = self.config.home.join(".incoming");
                let path = dir.join(format!("{}-{id}.part", std::process::id()));
                let made = std::fs::create_dir_all(&dir).and_then(|()| std::fs::File::create(&path));
                match made {
                    Ok(file) => p.back = Some((path, file, 0)),
                    Err(_) => too_many = true,
                }
            }
            if let Some((_, file, total)) = p.back.as_mut() {
                *total += bytes.len() as u64;
                too_many |= *total > MOST_BACK || file.write_all(bytes).is_err();
            }
        }
        if too_many {
            self.cancel_call(id, "The bytes the tab sent back could not be kept (more than 8 GB, or the disk is full).");
        }
    }

    /// Send a call's files to the page in chunks, never more than `AHEAD`
    /// chunks ahead of what it has taken.
    async fn stream_files(&self, id: u32) {
        let Some((files, mut acked)) = lock(&self.calls).get(&id).map(|p| (p.files.clone(), p.acked.subscribe())) else { return };
        let Some(tx) = lock(&self.page).as_ref().map(|p| p.tx.clone()) else { return };
        let mut seq = 0u32;
        let mut buf = vec![0u8; CHUNK];
        // Progress as the bytes go: at most every 1% (and the end), so a
        // client with a time limit sees the work moving.
        let total: u64 = files.iter().map(|(_, n)| *n).sum::<u64>().max(1);
        let mut sent = 0u64;
        let mut said = -1.0f64;
        for (path, listed) in files {
            let shown = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            // The page was told each file's size: exactly that many bytes go,
            // or the call fails (a file that changed would misalign the next).
            let changed = |now: u64| format!("{} changed while it was being opened (it was {listed} bytes, now {now}): open it again once it is finished.", path.display());
            let file = match tokio::fs::File::open(&path).await {
                Ok(f) => f,
                Err(e) => return self.cancel_call(id, &format!("{} could not be read: {e}.", path.display())),
            };
            match file.metadata().await {
                Ok(m) if m.len() == listed => {}
                Ok(m) => return self.cancel_call(id, &changed(m.len())),
                Err(e) => return self.cancel_call(id, &format!("{} could not be read: {e}.", path.display())),
            }
            let mut file = file.take(listed);
            let mut read = 0u64;
            loop {
                let n = match file.read(&mut buf).await {
                    Ok(0) if read == listed => break,
                    Ok(0) => return self.cancel_call(id, &changed(read)),
                    Ok(n) => n,
                    Err(e) => return self.cancel_call(id, &format!("{} could not be read: {e}.", path.display())),
                };
                read += n as u64;
                while seq >= acked.borrow().saturating_add(AHEAD) {
                    if acked.changed().await.is_err() {
                        return;
                    }
                }
                if !lock(&self.calls).contains_key(&id) || tx.send(Message::Binary(frame(id, seq, &buf[..n]).into())).is_err() {
                    return;
                }
                self.touch(id);
                seq = seq.wrapping_add(1);
                sent += n as u64;
                let fraction = (sent as f64 / total as f64).min(1.0);
                if fraction - said >= 0.01 || fraction >= 1.0 && said < 1.0 {
                    said = fraction;
                    self.progress(id, fraction / 2.0, &format!("Sending {shown}"));
                }
            }
            if let Ok(m) = tokio::fs::metadata(&path).await {
                if m.len() != listed {
                    return self.cancel_call(id, &changed(m.len()));
                }
            }
        }
    }

    async fn page_conn(self: Arc<Self>, socket: WebSocket) {
        let (mut sink, mut stream) = socket.split();
        let conn = self.next_conn.fetch_add(1, Ordering::SeqCst);
        let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
        // Looked at and taken under one lock: two tabs at the same instant never both win.
        let won = {
            let mut page = lock(&self.page);
            let free = page.is_none() && !self.closing.load(Ordering::SeqCst);
            if free {
                *page = Some(PageConn { conn, tx, info: PageInfo::default() });
            }
            free
        };
        if !won {
            let _ = sink.send(text(&json!({ "busy": BUSY }))).await;
            let _ = sink.close().await;
            return;
        }
        tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        self.agents_changed();
        self.peers_page();
        loop {
            let message = tokio::select! {
                m = stream.next() => m,
                () = self.quit.cancelled() => None,
            };
            let Some(message) = message else { break };
            match message {
                Ok(Message::Text(t)) => self.from_page_text(t.as_str()),
                Ok(Message::Binary(b)) => self.from_page_bytes(&b),
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
        {
            let mut page = lock(&self.page);
            if page.as_ref().is_some_and(|p| p.conn == conn) {
                *page = None;
            }
        }
        self.fail_all(PAGE_LOST);
        self.peers_page();
    }

    async fn peer_conn(self: Arc<Self>, socket: WebSocket, proof: String) {
        let (mut sink, mut stream) = socket.split();
        // The peer's proof: a file in this user's Alidian folder only its owner
        // may read. Showing its content proves this hub is that user's; then
        // the peer gives its key, and the key proves the peer.
        let shown = std::fs::File::open(self.config.home.join(".incoming").join(&proof)).ok().and_then(|f| {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut std::io::Read::take(f, 256), &mut text).ok().map(|_| text)
        });
        let Some(shown) = shown else { return };
        if sink.send(text(&json!({ "proof": shown }))).await.is_err() {
            return;
        }
        let first = tokio::time::timeout(Duration::from_secs(5), stream.next()).await;
        let keyed = match first {
            Ok(Some(Ok(Message::Text(t)))) => serde_json::from_str::<Value>(t.as_str()).ok().and_then(|v| v.get("key").and_then(Value::as_str).map(|k| same(k, &self.config.secret))).unwrap_or(false),
            _ => false,
        };
        if !keyed {
            let _ = sink.close().await;
            return;
        }
        let conn = self.next_conn.fetch_add(1, Ordering::SeqCst);
        let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
        lock(&self.peers).insert(conn, tx.clone());
        tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let _ = tx.send(text(&json!({ "page": self.page_info() })));
        loop {
            let message = tokio::select! {
                m = stream.next() => m,
                () = self.quit.cancelled() => None,
            };
            let Some(message) = message else { break };
            let t = match message {
                Ok(Message::Text(t)) => t,
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => continue,
            };
            let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
            if let Some(name) = v.get("hello").and_then(|h| h.get("name")).or_else(|| v.get("name")).and_then(Value::as_str) {
                self.set_name(conn, name.chars().take(40).collect());
            } else if let Some(c) = v.get("call") {
                let id = c.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
                let files = c.get("files").and_then(Value::as_array).map(|list| list.iter().filter_map(|f| Some((PathBuf::from(f.get(0)?.as_str()?), f.get(1)?.as_u64()?))).collect()).unwrap_or_default();
                let call = Call { agent: c.get("agent").and_then(Value::as_str).unwrap_or("").to_string(), who: c.get("who").and_then(Value::as_str).unwrap_or("").to_string(), tool: c.get("tool").and_then(Value::as_str).unwrap_or("").to_string(), args: c.get("args").cloned().unwrap_or(Value::Null), files };
                if let Err(error) = self.begin(call, Target::Peer { conn, id }) {
                    let _ = tx.send(text(&json!({ "fail": { "id": id, "error": error } })));
                }
            } else if let Some(id) = v.get("cancel").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
                let mine: Vec<u32> = lock(&self.calls).iter().filter(|(_, p)| matches!(p.target, Target::Peer { conn: c, id: i } if c == conn && i == id)).map(|(k, _)| *k).collect();
                for k in mine {
                    self.cancel_call(k, CANCELLED);
                }
            }
        }
        lock(&self.peers).remove(&conn);
        lock(&self.names).remove(&conn);
        self.agents_changed();
        let mine: Vec<u32> = lock(&self.calls).iter().filter(|(_, p)| matches!(p.target, Target::Peer { conn: c, .. } if c == conn)).map(|(k, _)| *k).collect();
        for k in mine {
            self.cancel_call(k, HUB_LOST);
        }
    }

    /// Serve the page and the peers until told to stop.
    async fn serve(self: Arc<Self>, listener: tokio::net::TcpListener, stop: Cancel) {
        let ticker = {
            let hub = self.clone();
            tokio::spawn(async move {
                let mut every = tokio::time::interval(Duration::from_millis(100));
                loop {
                    every.tick().await;
                    if hub.page_info().is_some_and(|p| p.hidden) {
                        hub.send_page(&json!({ "tick": 1 }));
                    }
                }
            })
        };
        let sweeper = {
            let hub = self.clone();
            tokio::spawn(async move {
                let mut every = tokio::time::interval(Duration::from_secs(1));
                loop {
                    every.tick().await;
                    let late: Vec<u32> = lock(&hub.calls).iter().filter(|(_, p)| p.last.elapsed() > TIMEOUT).map(|(k, _)| *k).collect();
                    for id in late {
                        hub.cancel_call(id, "The Alidian tab has not answered for 120 seconds.");
                    }
                }
            })
        };
        let app = Router::new().route("/page", get(page_handler)).route("/peer", get(peer_handler)).with_state(self.clone());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        stop.cancelled().await;
        // Let the page and the peers go first (their writers end, their
        // sockets close), then the port: an open socket must not hold it.
        self.closing.store(true, Ordering::SeqCst);
        self.quit.cancel();
        lock(&self.page).take();
        lock(&self.peers).clear();
        self.fail_all(HUB_LOST);
        ticker.abort();
        sweeper.abort();
        server.abort();
        let _ = server.await;
    }
}

fn local_host(headers: &HeaderMap, port: u16) -> bool {
    headers.get("host").and_then(|h| h.to_str().ok()).is_some_and(|h| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}"))
}

async fn page_handler(State(hub): State<Arc<Hub>>, headers: HeaderMap, ws: WebSocketUpgrade) -> Response {
    let origin = headers.get("origin").and_then(|o| o.to_str().ok());
    if !local_host(&headers, hub.config.port) || !origin.is_some_and(|o| hub.config.origins.iter().any(|x| x == o)) {
        return (StatusCode::FORBIDDEN, "Only Alidian's own page may connect here.").into_response();
    }
    ws.max_message_size(MOST_MESSAGE).max_frame_size(MOST_MESSAGE).on_upgrade(move |socket| hub.page_conn(socket))
}

/// Equal without telling by its timing how much of it matched.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// A proof file's name, as a peer gives it: `peer-<16 hex>.proof`.
fn proof_name(name: &str) -> bool {
    name.strip_prefix("peer-").and_then(|n| n.strip_suffix(".proof")).is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

async fn peer_handler(State(hub): State<Arc<Hub>>, headers: HeaderMap, Query(query): Query<HashMap<String, String>>, ws: WebSocketUpgrade) -> Response {
    let proof = query.get("proof").filter(|p| proof_name(p)).cloned();
    let Some(proof) = proof.filter(|_| local_host(&headers, hub.config.port) && !headers.contains_key("origin")) else {
        return (StatusCode::FORBIDDEN, "Only alidian-mcp may connect here.").into_response();
    };
    ws.max_message_size(MOST_MESSAGE).max_frame_size(MOST_MESSAGE).on_upgrade(move |socket| hub.peer_conn(socket, proof))
}

// --- a peer: calls passed through the hub -------------------------------------

type PeerMsg = tokio_tungstenite::tungstenite::Message;

pub(crate) struct Peer {
    /// This program's folder for files the page sent: the only place a reply's file may be.
    incoming: PathBuf,
    tx: mpsc::UnboundedSender<PeerMsg>,
    calls: Mutex<HashMap<u32, (oneshot::Sender<Result<Reply, String>>, Progress)>>,
    next: AtomicU32,
    page: Mutex<Option<PageInfo>>,
    closed: AtomicBool,
    gone: Notify,
}

impl Peer {
    /// Join the hub holding the port, once it shows it is this user's: it
    /// must read back a proof file only this user may read before the key
    /// is given. The proof file is removed however it ends.
    async fn connect(config: &Config, name: &str) -> Result<Arc<Peer>, String> {
        let incoming = config.home.join(".incoming");
        std::fs::create_dir_all(&incoming).map_err(|e| e.to_string())?;
        let token = crate::config::random_hex(32)?;
        let proof = format!("peer-{}.proof", crate::config::random_hex(8)?);
        let path = incoming.join(&proof);
        crate::config::write_private(&path, token.as_bytes(), true).map_err(|e| e.to_string())?;
        let joined = Self::join(config, name, &proof, &token, incoming).await;
        let _ = std::fs::remove_file(&path);
        joined
    }

    async fn join(config: &Config, name: &str, proof: &str, token: &str, incoming: PathBuf) -> Result<Arc<Peer>, String> {
        let url = format!("ws://127.0.0.1:{}/peer?proof={proof}", config.port);
        let limits = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default().max_message_size(Some(MOST_MESSAGE)).max_frame_size(Some(MOST_MESSAGE));
        let (socket, _) = tokio_tungstenite::connect_async_with_config(url, Some(limits), false).await.map_err(|e| e.to_string())?;
        let (mut sink, mut stream) = socket.split();
        let shown = match tokio::time::timeout(Duration::from_secs(5), stream.next()).await {
            Ok(Some(Ok(PeerMsg::Text(t)))) => serde_json::from_str::<Value>(t.as_str()).ok().and_then(|v| v.get("proof").and_then(Value::as_str).map(str::to_string)),
            _ => None,
        };
        if !shown.is_some_and(|s| same(&s, token)) {
            let _ = sink.close().await;
            return Err(format!("The program on port {} could not show it is this user's alidian-mcp: its key was not given.", config.port));
        }
        sink.send(PeerMsg::Text(json!({ "key": config.secret }).to_string().into())).await.map_err(|e| e.to_string())?;
        let (tx, mut rx) = mpsc::unbounded_channel::<PeerMsg>();
        let peer = Arc::new(Peer { incoming, tx, calls: Mutex::new(HashMap::new()), next: AtomicU32::new(1), page: Mutex::new(None), closed: AtomicBool::new(false), gone: Notify::new() });
        tokio::spawn(async move {
            while let Some(m) = rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let _ = peer.tx.send(PeerMsg::Text(json!({ "hello": { "name": name } }).to_string().into()));
        let reader = peer.clone();
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let PeerMsg::Text(t) = message else {
                    if matches!(message, PeerMsg::Close(_)) {
                        break;
                    }
                    continue;
                };
                let Ok(v) = serde_json::from_str::<Value>(t.as_str()) else { continue };
                reader.from_hub(&v);
            }
            reader.closed.store(true, Ordering::SeqCst);
            let waiting: Vec<_> = lock(&reader.calls).drain().collect();
            for (_, (done, _)) in waiting {
                let _ = done.send(Err(HUB_LOST.into()));
            }
            reader.gone.notify_waiters();
        });
        Ok(peer)
    }

    fn from_hub(&self, v: &Value) {
        let id = |x: &Value| x.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok());
        if let Some(page) = v.get("page") {
            *lock(&self.page) = serde_json::from_value::<Option<PageInfo>>(page.clone()).ok().flatten();
        } else if let Some(r) = v.get("reply") {
            if let Some((done, _)) = id(r).and_then(|i| lock(&self.calls).remove(&i)) {
                let file = r.get("file").and_then(Value::as_str).map(PathBuf::from);
                // A file the page sent is in this program's own folder, or refused.
                let ours = |f: &PathBuf| f.parent() == Some(self.incoming.as_path()) && f.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".part") && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.') && !n.contains(".."));
                let _ = done.send(match file {
                    Some(f) if !ours(&f) => Err("The alidian-mcp holding the port named a file outside this program's folder: refused.".into()),
                    file => Ok(Reply { value: r.get("value").cloned().unwrap_or(Value::Null), file }),
                });
            }
        } else if let Some(f) = v.get("fail") {
            if let Some((done, _)) = id(f).and_then(|i| lock(&self.calls).remove(&i)) {
                let _ = done.send(Err(f.get("error").and_then(Value::as_str).unwrap_or("The call failed.").to_string()));
            }
        } else if let Some(p) = v.get("progress") {
            let progress = id(p).and_then(|i| lock(&self.calls).get(&i).map(|(_, pr)| pr.clone()));
            if let Some(progress) = progress {
                progress(p.get("value").and_then(Value::as_f64).unwrap_or(0.0), p.get("note").and_then(Value::as_str).unwrap_or(""));
            }
        }
    }

    async fn call(&self, call: Call, progress: Progress, cancel: Cancel) -> Result<Reply, String> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(HUB_LOST.into());
        }
        // Paths go as text: one whose name is not text cannot be passed on.
        let mut files: Vec<Value> = Vec::new();
        for (p, n) in &call.files {
            let Some(text) = p.to_str() else {
                return Err(format!("The file name {} is not text, which alidian-mcp cannot pass on: rename the file.", p.to_string_lossy()));
            };
            files.push(json!([text, n]));
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let (done, rx) = oneshot::channel();
        lock(&self.calls).insert(id, (done, progress));
        let message = json!({ "call": { "id": id, "agent": call.agent, "who": call.who, "tool": call.tool, "args": call.args, "files": files } });
        if self.tx.send(PeerMsg::Text(message.to_string().into())).is_err() {
            lock(&self.calls).remove(&id);
            return Err(HUB_LOST.into());
        }
        tokio::select! {
            r = rx => r.unwrap_or_else(|_| Err(HUB_LOST.into())),
            () = cancel.cancelled() => {
                lock(&self.calls).remove(&id);
                let _ = self.tx.send(PeerMsg::Text(json!({ "cancel": id }).to_string().into()));
                Err(CANCELLED.into())
            }
        }
    }

    async fn closed(&self) {
        loop {
            let gone = self.gone.notified();
            if self.closed.load(Ordering::SeqCst) {
                return;
            }
            gone.await;
        }
    }

    fn close(&self) {
        let _ = self.tx.send(PeerMsg::Close(None));
    }
}

// --- the link: hub or peer, chosen and chosen again ----------------------------

/// A file in `.incoming` older than this was left by a program that ended
/// (killed, or a save that failed): the hub sweeps it when it starts.
const LEFT_BEHIND: Duration = Duration::from_secs(3600);

/// Remove the files of a folder last changed longer ago than `age`.
fn sweep(dir: &std::path::Path, age: Duration) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = entry.metadata().ok().filter(std::fs::Metadata::is_file).and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e > age);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[derive(Clone)]
enum Role {
    None,
    Hub(Arc<Hub>),
    Peer(Arc<Peer>),
}

struct Shared {
    config: Arc<Config>,
    name: Mutex<String>,
    role: Mutex<Role>,
    changed: Notify,
    stop: Cancel,
}

/// How this program reaches the Alidian tab.
#[derive(Clone)]
pub struct Link(Arc<Shared>);

impl Link {
    /// Take the hub's port, or pass calls through the program that has it.
    pub async fn start(config: Arc<Config>, name: String) -> Link {
        let link = Link(Arc::new(Shared { config, name: Mutex::new(name), role: Mutex::new(Role::None), changed: Notify::new(), stop: Cancel::new() }));
        let supervisor = link.clone();
        tokio::spawn(async move { supervisor.supervise().await });
        link.wait_role(Duration::from_secs(3)).await;
        link
    }

    fn set_role(&self, role: Role) {
        *lock(&self.0.role) = role;
        self.0.changed.notify_waiters();
    }

    fn role(&self) -> Role {
        lock(&self.0.role).clone()
    }

    async fn wait_role(&self, most: Duration) -> Role {
        let until = Instant::now() + most;
        loop {
            let changed = self.0.changed.notified();
            let role = self.role();
            if !matches!(role, Role::None) || Instant::now() >= until || self.0.stop.is_cancelled() {
                return role;
            }
            let _ = tokio::time::timeout(until.saturating_duration_since(Instant::now()), changed).await;
        }
    }

    async fn supervise(&self) {
        let config = self.0.config.clone();
        while !self.0.stop.is_cancelled() {
            match tokio::net::TcpListener::bind(("127.0.0.1", config.port)).await {
                Ok(listener) => {
                    sweep(&config.home.join(".incoming"), LEFT_BEHIND);
                    let hub = Hub::new(config.clone(), lock(&self.0.name).clone());
                    self.set_role(Role::Hub(hub.clone()));
                    hub.serve(listener, self.0.stop.clone()).await;
                    self.set_role(Role::None);
                    return;
                }
                Err(_) => {
                    let name = lock(&self.0.name).clone();
                    match Peer::connect(&config, &name).await {
                        Ok(peer) => {
                            self.set_role(Role::Peer(peer.clone()));
                            tokio::select! {
                                () = peer.closed() => {}
                                () = self.0.stop.cancelled() => peer.close(),
                            }
                            self.set_role(Role::None);
                        }
                        Err(_) => {
                            tokio::select! {
                                () = tokio::time::sleep(Duration::from_millis(300)) => {}
                                () = self.0.stop.cancelled() => {}
                            }
                        }
                    }
                }
            }
        }
    }

    /// Carry a call to the tab and bring back its reply.
    pub async fn call(&self, call: Call, progress: Progress, cancel: Cancel) -> Result<Reply, String> {
        match self.wait_role(Duration::from_secs(3)).await {
            Role::Hub(hub) => hub.call_local(call, progress, cancel).await,
            Role::Peer(peer) => peer.call(call, progress, cancel).await,
            Role::None => Err(format!("alidian-mcp could not use port {}: another program may hold it. Choose another port with --port, and the same one in Alidian's Agents panel.", self.0.config.port)),
        }
    }

    /// The tab connected, if any.
    pub fn page(&self) -> Option<PageInfo> {
        match self.role() {
            Role::Hub(hub) => hub.page_info(),
            Role::Peer(peer) => lock(&peer.page).clone(),
            Role::None => None,
        }
    }

    pub fn is_hub(&self) -> bool {
        matches!(self.role(), Role::Hub(_))
    }

    pub fn is_peer(&self) -> bool {
        matches!(self.role(), Role::Peer(_))
    }

    /// The name the agent gave itself, shown in the tab.
    pub fn set_name(&self, name: &str) {
        let name: String = name.chars().take(40).collect();
        *lock(&self.0.name) = name.clone();
        match self.role() {
            Role::Hub(hub) => hub.set_name(0, name),
            Role::Peer(peer) => {
                let _ = peer.tx.send(PeerMsg::Text(json!({ "name": name }).to_string().into()));
            }
            Role::None => {}
        }
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }

    /// Let the port and the tab go.
    pub fn stop(&self) {
        self.0.stop.cancel();
    }
}
