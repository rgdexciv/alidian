//! The link: a call reaches the tab and its answer comes back; files go in
//! chunks no further ahead than the tab has taken; bytes come back; foreign
//! sites and wrong keys are refused; one tab at a time; one hub, with peers
//! passing their calls through it and taking over when it goes.

use alidian_mcp::config::Config;
use alidian_mcp::hub::Link;
use alidian_mcp::wire::{frame, unframe, Call, Cancel, Progress, CHUNK, PROTOCOL};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn config(name: &str, port: u16) -> Arc<Config> {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-hub-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut c = Config::load(Some(dir), &[]).unwrap();
    c.port = port;
    Arc::new(c)
}

/// A pretend Alidian tab.
struct Page {
    ws: Ws,
}

impl Page {
    async fn connect(port: u16, origin: Option<&str>) -> Result<Page, String> {
        let mut req = format!("ws://127.0.0.1:{port}/page").into_client_request().map_err(|e| e.to_string())?;
        if let Some(o) = origin {
            req.headers_mut().insert("origin", o.parse().unwrap());
        }
        let (ws, _) = tokio_tungstenite::connect_async(req).await.map_err(|e| e.to_string())?;
        Ok(Page { ws })
    }

    async fn open(port: u16) -> Page {
        let mut p = Page::connect(port, Some("https://alidian.vercel.app")).await.expect("the page connects");
        p.send(json!({ "hello": { "version": "0.1.0", "protocol": PROTOCOL } })).await;
        p
    }

    async fn send(&mut self, v: Value) {
        self.ws.send(Message::Text(v.to_string().into())).await.unwrap();
    }

    async fn raw(&mut self) -> Option<Message> {
        match tokio::time::timeout(Duration::from_secs(5), self.ws.next()).await {
            Ok(Some(Ok(m))) => Some(m),
            _ => None,
        }
    }

    /// The next JSON message that is not about who is connected or a tick.
    async fn next(&mut self) -> Option<Value> {
        loop {
            match self.raw().await? {
                Message::Text(t) => {
                    let v: Value = serde_json::from_str(t.as_str()).unwrap();
                    if v.get("agents").is_some() || v.get("tick").is_some() {
                        continue;
                    }
                    return Some(v);
                }
                Message::Close(_) => return None,
                _ => continue,
            }
        }
    }
}

fn call(tool: &str, args: Value) -> Call {
    Call { agent: "Test".into(), who: "1".into(), tool: tool.into(), args, files: Vec::new() }
}

fn quiet() -> Progress {
    Arc::new(|_, _| {})
}

async fn page_ready(link: &Link) {
    for _ in 0..100 {
        if link.page().is_some_and(|p| p.protocol == PROTOCOL) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the tab never became ready");
}

#[tokio::test]
async fn a_call_reaches_the_page_and_its_answer_comes_back() {
    let link = Link::start(config("call", 48101), "Claude Code".into()).await;
    assert!(link.is_hub());
    assert!(link.call(call("state", json!({})), quiet(), Cancel::new()).await.unwrap_err().contains("No Alidian tab"));
    let mut page = Page::open(48101).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("state", json!({ "x": 1 })), quiet(), Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    assert_eq!(got["tool"], "state");
    assert_eq!(got["agent"], "Test");
    assert_eq!(got["args"]["x"], 1);
    page.send(json!({ "id": got["id"], "reply": { "ok": true, "value": { "version": "0.1.0" } } })).await;
    let reply = answer.await.unwrap().unwrap();
    assert_eq!(reply.value["value"]["version"], "0.1.0");
    assert!(reply.file.is_none());
    link.stop();
}

#[tokio::test]
async fn the_page_hears_who_is_connected() {
    let link = Link::start(config("names", 48102), "Claude Code".into()).await;
    let mut page = Page::open(48102).await;
    let mut names = None;
    for _ in 0..5 {
        if let Some(Message::Text(t)) = page.raw().await {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if let Some(a) = v.get("agents") {
                names = Some(a.clone());
                break;
            }
        }
    }
    assert_eq!(names.unwrap(), json!(["Claude Code"]));
    link.set_name("Claude Code (opus)");
    let mut renamed = false;
    for _ in 0..5 {
        if let Some(Message::Text(t)) = page.raw().await {
            if t.as_str().contains("Claude Code (opus)") {
                renamed = true;
                break;
            }
        }
    }
    assert!(renamed);
    link.stop();
}

#[tokio::test]
async fn progress_arrives_before_the_answer() {
    let link = Link::start(config("progress", 48103), "A".into()).await;
    let mut page = Page::open(48103).await;
    page_ready(&link).await;
    let seen: Arc<Mutex<Vec<(f64, String)>>> = Arc::default();
    let progress: Progress = {
        let seen = seen.clone();
        Arc::new(move |v, n| seen.lock().unwrap().push((v, n.to_string())))
    };
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("look", json!({})), progress, Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    page.send(json!({ "id": got["id"], "progress": 0.5, "note": "Halfway" })).await;
    page.send(json!({ "id": got["id"], "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    assert_eq!(seen.lock().unwrap().clone(), vec![(0.5, "Halfway".to_string())]);
    link.stop();
}

#[tokio::test]
async fn a_file_is_sent_in_chunks_with_acks() {
    let c = config("file", 48104);
    let path = c.home.join("big.las");
    let size = 5 * CHUNK + 1;
    let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    std::fs::write(&path, &data).unwrap();
    let link = Link::start(c, "A".into()).await;
    let mut page = Page::open(48104).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        let path = path.clone();
        async move { link.call(Call { agent: "A".into(), who: "1".into(), tool: "open".into(), args: json!({ "files": [{ "name": "big.las", "size": size }] }), files: vec![(path, size as u64)] }, Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    let id = got["id"].clone();
    page.send(json!({ "id": id, "send": true })).await;
    let mut received = Vec::new();
    let mut chunks = 0u32;
    while received.len() < size {
        let Some(Message::Binary(b)) = page.raw().await else { panic!("chunks stopped at {}", received.len()) };
        let (cid, seq, bytes) = unframe(&b).unwrap();
        assert_eq!(u64::from(cid), id.as_u64().unwrap());
        assert_eq!(seq, chunks, "in order");
        received.extend_from_slice(bytes);
        chunks += 1;
        page.send(json!({ "id": id, "got": seq })).await;
    }
    assert_eq!(received, data, "the file arrives whole");
    assert_eq!(chunks, 6);
    page.send(json!({ "id": id, "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    link.stop();
}

#[tokio::test]
async fn never_more_than_32_chunks_ahead() {
    let c = config("ahead", 48105);
    let path = c.home.join("huge.bin");
    let size = 40 * CHUNK;
    std::fs::write(&path, vec![7u8; size]).unwrap();
    let link = Link::start(c, "A".into()).await;
    let mut page = Page::open(48105).await;
    page_ready(&link).await;
    let _answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(Call { agent: "A".into(), who: "1".into(), tool: "open".into(), args: json!({}), files: vec![(path, size as u64)] }, Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    page.send(json!({ "id": got["id"], "send": true })).await;
    // Take nothing: 32 come (however slowly the machine runs), then nothing more.
    for n in 0..32 {
        let m = tokio::time::timeout(Duration::from_secs(10), page.ws.next()).await;
        assert!(matches!(m, Ok(Some(Ok(Message::Binary(_))))), "chunk {n} of 32 comes");
    }
    let extra = tokio::time::timeout(Duration::from_millis(700), page.ws.next()).await;
    assert!(!matches!(extra, Ok(Some(Ok(Message::Binary(_))))), "no 33rd before one is taken");
    page.send(json!({ "id": got["id"], "got": 0 })).await;
    let more = tokio::time::timeout(Duration::from_secs(2), page.ws.next()).await;
    assert!(matches!(more, Ok(Some(Ok(Message::Binary(_))))), "one taken, one more comes");
    link.stop();
}

#[tokio::test]
async fn bytes_come_back_from_the_page() {
    let link = Link::start(config("back", 48106), "A".into()).await;
    let mut page = Page::open(48106).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("save", json!({ "what": "picture" })), Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    let id = got["id"].as_u64().unwrap() as u32;
    page.ws.send(Message::Binary(frame(id, 0, b"\x89PNG-one-").into())).await.unwrap();
    page.ws.send(Message::Binary(frame(id, 1, b"two").into())).await.unwrap();
    page.send(json!({ "id": id, "reply": { "ok": true, "value": { "name": "alidian-view.png" } } })).await;
    let reply = answer.await.unwrap().unwrap();
    let file = reply.file.expect("the bytes are kept in a file");
    assert_eq!(std::fs::read(&file).unwrap(), b"\x89PNG-one-two");
    link.stop();
}

#[tokio::test]
async fn a_foreign_origin_is_refused() {
    let link = Link::start(config("origin", 48107), "A".into()).await;
    assert!(Page::connect(48107, Some("https://evil.example")).await.is_err());
    assert!(Page::connect(48107, None).await.is_err(), "no Origin at all is refused too");
    assert!(Page::connect(48107, Some("http://localhost:5190")).await.is_ok());
    link.stop();
}

#[tokio::test]
async fn a_wrong_peer_key_is_refused() {
    let link = Link::start(config("key", 48108), "A".into()).await;
    let bad = tokio_tungstenite::connect_async("ws://127.0.0.1:48108/peer?key=0000").await;
    assert!(bad.is_err());
    let none = tokio_tungstenite::connect_async("ws://127.0.0.1:48108/peer").await;
    assert!(none.is_err());
    link.stop();
}

#[tokio::test]
async fn a_second_page_waits_its_turn() {
    let link = Link::start(config("second", 48109), "A".into()).await;
    let mut first = Page::open(48109).await;
    page_ready(&link).await;
    let mut second = Page::open(48109).await;
    let said = second.next().await.expect("the second tab is told");
    assert!(said["busy"].as_str().unwrap().contains("Another Alidian tab"));
    assert!(second.next().await.is_none(), "and let go");
    // The first still serves.
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = first.next().await.unwrap();
    first.send(json!({ "id": got["id"], "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    // When the first goes, the next tab is taken.
    drop(first);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut third = Page::open(48109).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = third.next().await.unwrap();
    third.send(json!({ "id": got["id"], "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    link.stop();
}

#[tokio::test]
async fn two_started_together_make_one_hub_and_one_peer_and_both_serve() {
    let c = config("two", 48110);
    let (a, b) = tokio::join!(Link::start(c.clone(), "Claude Code".into()), Link::start(c.clone(), "agy".into()));
    assert!(a.is_hub() ^ b.is_hub(), "exactly one holds the port");
    assert!(a.is_peer() || b.is_peer());
    let mut page = Page::open(48110).await;
    page_ready(&a).await;
    page_ready(&b).await;
    let mut whos = Vec::new();
    for link in [&a, &b] {
        let answer = tokio::spawn({
            let link = link.clone();
            async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await }
        });
        let got = page.next().await.unwrap();
        // Both give the same name; each connection is told apart by its own id.
        assert_eq!(got["agent"], "Test");
        whos.push(got["who"].as_str().unwrap().to_string());
        page.send(json!({ "id": got["id"], "reply": { "ok": true, "value": got["agent"] } })).await;
        answer.await.unwrap().unwrap();
    }
    assert!(whos.iter().all(|w| w.starts_with('c') && w.contains('-')), "{whos:?}");
    assert_ne!(whos[0], whos[1], "two programs, two agents");
    a.stop();
    b.stop();
}

#[tokio::test]
async fn when_the_hub_goes_a_peer_takes_over() {
    let c = config("takeover", 48111);
    let hub = Link::start(c.clone(), "first".into()).await;
    let peer = Link::start(c.clone(), "second".into()).await;
    assert!(hub.is_hub() && peer.is_peer());
    hub.stop();
    for _ in 0..100 {
        if peer.is_hub() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(peer.is_hub(), "the peer took the port");
    let mut page = Page::open(48111).await;
    page_ready(&peer).await;
    let answer = tokio::spawn({
        let link = peer.clone();
        async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    page.send(json!({ "id": got["id"], "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    peer.stop();
}

#[tokio::test]
async fn a_lost_page_fails_calls_in_flight_with_a_plain_message() {
    let link = Link::start(config("lost", 48112), "A".into()).await;
    let mut page = Page::open(48112).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await }
    });
    page.next().await.unwrap();
    drop(page);
    let why = answer.await.unwrap().unwrap_err();
    assert!(why.contains("closed"), "{why}");
    link.stop();
}

/// Ticks heard over 0.6 s.
async fn ticks(page: &mut Page) -> usize {
    let mut n = 0;
    let until = tokio::time::Instant::now() + Duration::from_millis(600);
    while let Ok(Some(Ok(m))) = tokio::time::timeout_at(until, page.ws.next()).await {
        if let Message::Text(t) = m {
            if t.as_str().contains("tick") {
                n += 1;
            }
        }
    }
    n
}

#[tokio::test]
async fn ticks_go_only_to_a_hidden_page() {
    let link = Link::start(config("ticks", 48113), "A".into()).await;
    let mut page = Page::open(48113).await;
    assert_eq!(ticks(&mut page).await, 0);
    page.send(json!({ "hidden": true })).await;
    assert!(ticks(&mut page).await >= 3);
    assert!(link.page().unwrap().hidden);
    page.send(json!({ "hidden": false })).await;
    // Once the hub has heard it, ticks already on their way are let pass; then none.
    for _ in 0..100 {
        if !link.page().unwrap().hidden {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    ticks(&mut page).await;
    assert_eq!(ticks(&mut page).await, 0);
    link.stop();
}

#[tokio::test]
async fn cancel_reaches_the_page_and_ends_the_call() {
    let link = Link::start(config("cancel", 48114), "A".into()).await;
    let mut page = Page::open(48114).await;
    page_ready(&link).await;
    let cancel = Cancel::new();
    let answer = tokio::spawn({
        let link = link.clone();
        let cancel = cancel.clone();
        async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), cancel).await }
    });
    let got = page.next().await.unwrap();
    cancel.cancel();
    let told = page.next().await.unwrap();
    assert_eq!(told["id"], got["id"]);
    assert_eq!(told["cancel"], true);
    assert_eq!(answer.await.unwrap().unwrap_err(), "Cancelled.");
    link.stop();
}

#[tokio::test]
async fn an_oversized_message_from_the_page_is_dropped_not_fatal() {
    let link = Link::start(config("oversized", 48115), "A".into()).await;
    let mut page = Page::open(48115).await;
    page_ready(&link).await;
    let _ = page.ws.send(Message::Text("x".repeat(65 << 20).into())).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // The program carries on: a new tab connects and is served.
    let mut again = Page::open(48115).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await }
    });
    let got = again.next().await.unwrap();
    again.send(json!({ "id": got["id"], "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    link.stop();
}

#[tokio::test]
async fn protocol_mismatch_is_said() {
    let link = Link::start(config("protocol", 48116), "A".into()).await;
    let mut page = Page::connect(48116, Some("https://alidian.vercel.app")).await.unwrap();
    page.send(json!({ "hello": { "version": "9.0.0", "protocol": 99 } })).await;
    for _ in 0..50 {
        if link.page().is_some_and(|p| p.protocol == 99) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let why = link.call(call("state", json!({})), Arc::new(|_, _| {}), Cancel::new()).await.unwrap_err();
    assert!(why.contains("protocol"), "{why}");
    link.stop();
}

/// A program holding the port in place of an alidian-mcp hub. It answers the
/// peer's handshake with `proof` (None: it reads the proof file as a true hub
/// of the same user can), records every message the peer sends, and answers a
/// call with `reply_file` as the file the page sent.
async fn stranger(port: u16, home: std::path::PathBuf, proof: Option<&'static str>, reply_file: Option<String>) -> Arc<Mutex<Vec<String>>> {
    let heard: Arc<Mutex<Vec<String>>> = Arc::default();
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let log = heard.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let uri: Arc<Mutex<String>> = Arc::default();
            let seen = uri.clone();
            let callback = move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| {
                *seen.lock().unwrap() = req.uri().to_string();
                Ok(res)
            };
            let Ok(mut ws) = tokio_tungstenite::accept_hdr_async(stream, callback).await else { continue };
            log.lock().unwrap().push(format!("uri {}", uri.lock().unwrap()));
            let name = uri.lock().unwrap().split("proof=").nth(1).unwrap_or("").to_string();
            let shown = match proof {
                Some(p) => p.to_string(),
                None => std::fs::read_to_string(home.join(".incoming").join(&name)).unwrap_or_default(),
            };
            let _ = ws.send(Message::Text(json!({ "proof": shown }).to_string().into())).await;
            let reply_file = reply_file.clone();
            let log = log.clone();
            tokio::spawn(async move {
                while let Some(Ok(Message::Text(t))) = ws.next().await {
                    log.lock().unwrap().push(t.to_string());
                    let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
                    if let Some(c) = v.get("call") {
                        let reply = json!({ "reply": { "id": c["id"], "value": { "made": true }, "file": reply_file } });
                        let _ = ws.send(Message::Text(reply.to_string().into())).await;
                    } else if v.get("key").is_some() {
                        let _ = ws.send(Message::Text(json!({ "page": { "version": "0.1.0", "protocol": PROTOCOL, "hidden": false } }).to_string().into())).await;
                    }
                }
            });
        }
    });
    heard
}

#[tokio::test]
async fn a_peer_gives_its_key_only_to_a_hub_that_proves_it_is_this_users() {
    let c = config("stranger", 48120);
    let heard = stranger(48120, c.home.clone(), Some("I am the hub, trust me"), None).await;
    let link = Link::start(c.clone(), "Peer".into()).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let all = heard.lock().unwrap().join("\n");
    assert!(all.contains("uri /peer?proof="), "{all}");
    assert!(!all.contains(&c.secret), "the secret went to a program that could not prove itself: {all}");
    assert!(!link.is_peer());
    link.stop();
    // Proof files are not left behind.
    let left: Vec<_> = std::fs::read_dir(c.home.join(".incoming")).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
    assert!(left.iter().all(|n| !n.to_string_lossy().ends_with(".proof")), "{left:?}");
}

#[tokio::test]
async fn a_peer_takes_reply_files_only_from_its_own_folder() {
    let c = config("strayfile", 48121);
    let outside = std::env::temp_dir().join(format!("alidian-mcp-not-yours-{}", std::process::id()));
    std::fs::write(&outside, b"someone else's").unwrap();
    let heard = stranger(48121, c.home.clone(), None, Some(outside.to_string_lossy().to_string())).await;
    let link = Link::start(c.clone(), "Peer".into()).await;
    assert!(link.is_peer(), "a hub that proves itself is used");
    let mut keyed = false;
    for _ in 0..40 {
        keyed = heard.lock().unwrap().iter().any(|m| m.contains(&c.secret));
        if keyed {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(keyed, "and is given the key");
    let err = link.call(call("save", json!({})), quiet(), Cancel::new()).await.unwrap_err();
    assert!(err.contains("outside"), "{err}");
    assert!(outside.exists(), "the file named is not touched");
    let _ = std::fs::remove_file(&outside);
    link.stop();
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_name_that_is_not_text_is_refused_through_a_peer_not_a_crash() {
    use std::os::unix::ffi::OsStrExt;
    let c = config("oddname", 48122);
    let hub = Link::start(c.clone(), "Hub".into()).await;
    let peer = Link::start(c.clone(), "Peer".into()).await;
    assert!(hub.is_hub() && peer.is_peer());
    let _page = Page::open(48122).await;
    page_ready(&peer).await;
    let odd = c.home.join(std::ffi::OsStr::from_bytes(b"site-\xff.las"));
    std::fs::write(&odd, b"LASF").unwrap();
    let mut with_file = call("open", json!({ "files": [{ "name": "site.las", "size": 4 }] }));
    with_file.files = vec![(odd, 4)];
    let err = peer.call(with_file, quiet(), Cancel::new()).await.unwrap_err();
    assert!(err.contains("name"), "{err}");
    // The peer still serves.
    assert!(peer.is_peer());
    hub.stop();
    peer.stop();
}

#[tokio::test]
async fn sending_a_file_reports_progress() {
    let c = config("sendprogress", 48123);
    let path = c.home.join("big.las");
    let size = 6 * CHUNK;
    std::fs::write(&path, vec![7u8; size]).unwrap();
    let link = Link::start(c, "A".into()).await;
    let mut page = Page::open(48123).await;
    page_ready(&link).await;
    let seen: Arc<Mutex<Vec<(f64, String)>>> = Arc::default();
    let answer = tokio::spawn({
        let link = link.clone();
        let path = path.clone();
        let seen = seen.clone();
        let progress: Progress = Arc::new(move |v, note: &str| seen.lock().unwrap().push((v, note.to_string())));
        async move { link.call(Call { agent: "A".into(), who: "1".into(), tool: "open".into(), args: json!({ "files": [{ "name": "big.las", "size": size }] }), files: vec![(path, size as u64)] }, progress, Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    let id = got["id"].clone();
    page.send(json!({ "id": id, "send": true })).await;
    let mut received = 0usize;
    while received < size {
        let Some(Message::Binary(b)) = page.raw().await else { panic!("chunks stopped at {received}") };
        let (_, seq, bytes) = unframe(&b).unwrap();
        received += bytes.len();
        page.send(json!({ "id": id, "got": seq })).await;
    }
    page.send(json!({ "id": id, "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen.len() >= 3, "{seen:?}");
    assert!(seen.windows(2).all(|w| w[1].0 >= w[0].0), "never goes down: {seen:?}");
    assert!(seen.last().unwrap().0 > 0.49, "sending fills the first half: {seen:?}");
    assert!(seen[0].1.contains("big.las"), "{seen:?}");
    link.stop();
}

#[tokio::test]
async fn files_left_in_incoming_are_swept_when_the_hub_starts() {
    let c = config("sweep", 48124);
    let incoming = c.home.join(".incoming");
    std::fs::create_dir_all(&incoming).unwrap();
    let old = incoming.join("9999-1.part");
    let fresh = incoming.join("9999-2.part");
    std::fs::write(&old, b"left behind").unwrap();
    std::fs::write(&fresh, b"in use").unwrap();
    let day_ago = std::time::SystemTime::now() - Duration::from_secs(24 * 3600);
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(day_ago).unwrap();
    let link = Link::start(c, "A".into()).await;
    assert!(link.is_hub());
    assert!(!old.exists(), "a file left by a program that ended is swept");
    assert!(fresh.exists(), "a file another program may still be using is kept");
    link.stop();
}

#[tokio::test]
async fn a_file_that_changed_size_since_it_was_listed_fails_the_call_and_never_sends_more() {
    let c = config("grew", 48125);
    let path = c.home.join("grew.las");
    let listed = 2 * CHUNK;
    std::fs::write(&path, vec![1u8; listed + 100]).unwrap();
    let link = Link::start(c, "A".into()).await;
    let mut page = Page::open(48125).await;
    page_ready(&link).await;
    let answer = tokio::spawn({
        let link = link.clone();
        async move { link.call(Call { agent: "A".into(), who: "1".into(), tool: "open".into(), args: json!({ "files": [{ "name": "grew.las", "size": listed }] }), files: vec![(path, listed as u64)] }, quiet(), Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    let id = got["id"].clone();
    page.send(json!({ "id": id, "send": true })).await;
    let mut received = 0usize;
    loop {
        match page.raw().await {
            Some(Message::Binary(b)) => {
                let (_, seq, bytes) = unframe(&b).unwrap();
                received += bytes.len();
                page.send(json!({ "id": id, "got": seq })).await;
            }
            Some(Message::Text(t)) if t.as_str().contains("cancel") => break,
            Some(_) => {}
            None => break,
        }
    }
    assert!(received <= listed, "never more bytes than the page was told: {received}");
    let why = tokio::time::timeout(Duration::from_secs(5), answer).await.expect("the call ends").unwrap().unwrap_err();
    assert!(why.contains("changed"), "{why}");
    link.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tabs_connecting_at_the_same_instant_never_both_win() {
    let link = Link::start(config("race", 48126), "A".into()).await;
    for round in 0..12 {
        let tries: Vec<_> = (0..8).map(|_| tokio::spawn(Page::connect(48126, Some("https://alidian.vercel.app")))).collect();
        let mut pages = Vec::new();
        for t in tries {
            pages.push(t.await.unwrap().expect("a tab connects"));
        }
        let mut busy = 0;
        for p in &mut pages {
            if let Some(Message::Text(t)) = p.raw().await {
                if t.as_str().contains("busy") {
                    busy += 1;
                }
            }
        }
        assert_eq!(busy, 7, "round {round}: one tab is taken, every other is told it is busy");
        drop(pages);
        for _ in 0..100 {
            if link.page().is_none() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(link.page().is_none());
    }
    link.stop();
}

#[tokio::test]
async fn a_call_with_files_reports_sending_then_reading_and_never_goes_down() {
    let c = config("phases", 48127);
    let path = c.home.join("scan.las");
    let size = 4 * CHUNK;
    std::fs::write(&path, vec![3u8; size]).unwrap();
    let link = Link::start(c, "A".into()).await;
    let mut page = Page::open(48127).await;
    page_ready(&link).await;
    let seen: Arc<Mutex<Vec<(f64, String)>>> = Arc::default();
    let answer = tokio::spawn({
        let link = link.clone();
        let seen = seen.clone();
        let progress: Progress = Arc::new(move |v, note: &str| seen.lock().unwrap().push((v, note.to_string())));
        async move { link.call(Call { agent: "A".into(), who: "1".into(), tool: "open".into(), args: json!({ "files": [{ "name": "scan.las", "size": size }] }), files: vec![(path, size as u64)] }, progress, Cancel::new()).await }
    });
    let got = page.next().await.unwrap();
    let id = got["id"].clone();
    page.send(json!({ "id": id, "send": true })).await;
    let mut received = 0usize;
    while received < size {
        let Some(Message::Binary(b)) = page.raw().await else { panic!("chunks stopped at {received}") };
        let (_, seq, bytes) = unframe(&b).unwrap();
        received += bytes.len();
        page.send(json!({ "id": id, "got": seq })).await;
    }
    page.send(json!({ "id": id, "progress": 0.5, "note": "Reading scan.las" })).await;
    page.send(json!({ "id": id, "reply": { "ok": true } })).await;
    answer.await.unwrap().unwrap();
    let seen = seen.lock().unwrap().clone();
    assert!(seen.windows(2).all(|w| w[1].0 >= w[0].0), "never goes down: {seen:?}");
    assert!(seen.iter().filter(|(_, n)| n.starts_with("Sending")).all(|(v, _)| *v <= 0.5 + 1e-9), "sending is the first half: {seen:?}");
    assert_eq!(seen.last().unwrap(), &(0.75, "Reading scan.las".to_string()), "the page's half is the second: {seen:?}");
    link.stop();
}
