//! The fourteen tools agents use, against a pretend Alidian tab that answers
//! as the engine does: status, commands, run (a checkpoint first when the
//! project changed), read, files, open (bytes sent), save (written, never
//! over a file), look (a picture and its marks), pointer, key, wait (with
//! progress, ended by Stop), query, recipes (over files), checkpoints.

use alidian_mcp::checkpoint::Store;
use alidian_mcp::config::Config;
use alidian_mcp::hub::Link;
use alidian_mcp::mcp::{Content, Ctx, Tools};
use alidian_mcp::tools::AlidianTools;
use alidian_mcp::wire::{frame, unframe, Cancel, PROTOCOL};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

fn config(name: &str, port: u16) -> Arc<Config> {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-tools-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut c = Config::load(Some(dir), &[]).unwrap();
    c.port = port;
    Arc::new(c)
}

/// What the pretend engine remembers.
#[derive(Default)]
struct Engine {
    rev: u64,
    seen: Vec<(String, Value)>,
    /// Polls of state still to answer busy.
    busy: u32,
    stopped: bool,
    recipe_polls: u32,
    opened: Vec<(String, Vec<u8>)>,
    clouds: Vec<String>,
    /// The tab's refusal of every call, as when the user switched agents off.
    refuse: Option<String>,
    /// A tab whose state is not an object (an older or broken page).
    odd_state: bool,
    /// Large replies come as bytes: the checkpoint's project, saved files.
    as_bytes: bool,
    /// Closing a cloud is refused.
    refuse_close: bool,
}

/// A pretend tab: answers every call as the engine would.
async fn pretend(port: u16, engine: Arc<Mutex<Engine>>) {
    pretend_as(port, engine, "").await;
}

/// A pretend tab that names itself (a page load's own id) in its hello.
async fn pretend_as(port: u16, engine: Arc<Mutex<Engine>>, tab: &'static str) {
    let mut req = format!("ws://127.0.0.1:{port}/page").into_client_request().unwrap();
    req.headers_mut().insert("origin", "http://localhost:5190".parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req).await.unwrap();
    ws.send(Message::Text(json!({ "hello": { "version": "0.1.0", "protocol": PROTOCOL, "tab": tab } }).to_string().into())).await.unwrap();
    let mut receiving: Option<(u64, Vec<(String, u64)>, Vec<u8>)> = None;
    while let Some(Ok(m)) = ws.next().await {
        let call: Value = match m {
            Message::Text(t) => serde_json::from_str(t.as_str()).unwrap(),
            Message::Binary(b) => {
                let (id, seq, bytes) = unframe(&b).unwrap();
                if let Some((rid, files, got)) = receiving.as_mut() {
                    got.extend_from_slice(bytes);
                    ws.send(Message::Text(json!({ "id": id, "got": seq }).to_string().into())).await.unwrap();
                    let want: u64 = files.iter().map(|f| f.1).sum();
                    if got.len() as u64 == want {
                        let mut at = 0usize;
                        for (name, size) in files.iter() {
                            engine.lock().unwrap().opened.push((name.clone(), got[at..at + *size as usize].to_vec()));
                            engine.lock().unwrap().clouds.push(name.clone());
                            at += *size as usize;
                        }
                        let reply = json!({ "id": *rid, "reply": { "ok": true, "value": { "page": "open", "as": "cloud" }, "rev": 1 } });
                        receiving = None;
                        ws.send(Message::Text(reply.to_string().into())).await.unwrap();
                    }
                }
                continue;
            }
            _ => continue,
        };
        let Some(id) = call.get("id").and_then(Value::as_u64) else { continue };
        if call.get("cancel").is_some() {
            continue;
        }
        let tool = call["tool"].as_str().unwrap().to_string();
        let args = call["args"].clone();
        engine.lock().unwrap().seen.push((tool.clone(), args.clone()));
        let rev = engine.lock().unwrap().rev;
        let ok = |value: Value, rev: u64| json!({ "id": id, "reply": { "ok": true, "value": value, "rev": rev } });
        let refusal = engine.lock().unwrap().refuse.clone();
        let reply = match tool.as_str() {
            _ if refusal.is_some() => json!({ "id": id, "reply": { "ok": false, "error": refusal, "rev": rev } }),
            "state" if engine.lock().unwrap().odd_state => ok(json!([1, 2, 3]), rev),
            "state" => {
                let mut e = engine.lock().unwrap();
                let busy = e.busy > 0;
                e.busy = e.busy.saturating_sub(1);
                let recipe = if e.recipe_polls > 0 {
                    e.recipe_polls -= 1;
                    json!({ "name": "Topo survey", "step": 2, "of": 4, "waiting": true, "done": false })
                } else {
                    json!({ "name": "Topo survey", "done": true, "failed_at": null, "cancelled": false })
                };
                let clouds: Vec<Value> = e.clouds.iter().enumerate().map(|(i, n)| json!({ "id": i, "name": n })).collect();
                ok(json!({ "version": "0.1.0", "level": "full", "stopped": e.stopped, "busy": busy, "analyses": if busy { json!([{ "job": 1, "title": "Classify", "progress": 0.4 }]) } else { json!([]) }, "jobs": [], "clouds": clouds, "recipe": recipe, "hidden": false }), rev)
            }
            "checkpoint" if engine.lock().unwrap().as_bytes => {
                let project = format!("{{\"alidian\":\"project\",\"rev\":{rev},\"as\":\"bytes\"}}");
                ws.send(Message::Binary(frame(id as u32, 0, project.as_bytes()).into())).await.unwrap();
                ok(json!({ "clips": "[]" }), rev)
            }
            "checkpoint" => ok(json!({ "project": format!("{{\"alidian\":\"project\",\"rev\":{rev}}}"), "clips": "[]" }), rev),
            "save" if engine.lock().unwrap().as_bytes && args["what"] == "measurements" => {
                ws.send(Message::Binary(frame(id as u32, 0, b"name,value\nDistance 1,5.000 m\n").into())).await.unwrap();
                ok(json!({ "step": 3, "name": "alidian-measurements.csv" }), rev)
            }
            "run" => {
                let id_run = args["id"].as_str().unwrap_or("").to_string();
                if id_run == "scene.close" && engine.lock().unwrap().refuse_close {
                    json!({ "id": id, "reply": { "ok": false, "error": "\"scene.close\" removes, replaces or resets something, which Work does not allow.", "rev": rev } })
                } else if id_run == "query.ask" {
                    ok(json!({ "value": { "query": 7 }, "said": "" }), rev)
                } else if id_run.starts_with("view.") {
                    ok(json!({ "value": null, "said": "" }), rev)
                } else {
                    engine.lock().unwrap().rev += 1;
                    ok(json!({ "value": null, "said": format!("Ran {id_run}.") }), rev + 1)
                }
            }
            "answer" => ok(json!({ "done": true, "answer": { "count": 566 } }), rev),
            "read" => ok(json!({ "topic": args["topic"] }), rev),
            "commands" => ok(json!({ "total": 1, "commands": [{ "id": "analysis.dtm" }] }), rev),
            "recipes" => ok(json!({ "recipes": [{ "name": "Topo survey", "builtin": true, "steps": [] }, { "name": "Mine", "builtin": false, "about": "", "note": "", "steps": [{ "run": "analysis.dtm", "args": { "cell": 1 } }] }] }), rev),
            "save" => match args["what"].as_str() {
                Some("measurements") => ok(json!({ "step": 3, "file": { "name": "alidian-measurements.csv", "text": "name,value\nDistance 1,5.000 m\n" } }), rev),
                Some("label-files") => ok(json!({ "step": 3, "file": { "name": "alidian-classes-labels.zip", "base64": "UEsDBA==" } }), rev),
                Some("picture") | Some("cloud") | Some("report") => {
                    ws.send(Message::Binary(frame(id as u32, 0, b"BYTES-OF-THE-PAGE").into())).await.unwrap();
                    let name = if args["what"] == "cloud" { "yard-export.las" } else { "alidian-view.png" };
                    ok(json!({ "page": args["what"], "name": name, "step": 4 }), rev)
                }
                _ => json!({ "id": id, "reply": { "ok": false, "error": "What to save is one of: measurements, ...", "rev": rev } }),
            },
            "look" => {
                ws.send(Message::Binary(frame(id as u32, 0, b"\x89PNG-picture").into())).await.unwrap();
                ok(json!({ "page": "look", "marks": [{ "n": 1, "what": "box", "id": "obj-1", "name": "Car 1", "label": "car", "world": [1, 2, 3], "at": [0.5, 0.5] }], "ticks": [] }), rev)
            }
            "open" => {
                let files: Vec<(String, u64)> = args["files"].as_array().unwrap().iter().map(|f| (f["name"].as_str().unwrap().to_string(), f["size"].as_u64().unwrap())).collect();
                let empty = files.iter().all(|f| f.1 == 0);
                receiving = Some((id, files.clone(), Vec::new()));
                ws.send(Message::Text(json!({ "id": id, "send": true }).to_string().into())).await.unwrap();
                if empty {
                    for (name, _) in &files {
                        engine.lock().unwrap().clouds.push(name.clone());
                    }
                    receiving = None;
                    ok(json!({ "page": "open", "as": "cloud" }), rev)
                } else {
                    continue;
                }
            }
            "restore" => ok(json!({ "restored": true, "kept": [], "note": "Point changes stay." }), rev),
            "pointer" | "key" => {
                engine.lock().unwrap().rev += 1;
                ok(json!({ "x": 1 }), rev + 1)
            }
            _ => json!({ "id": id, "reply": { "ok": false, "error": format!("There is no tool {tool}."), "rev": rev } }),
        };
        ws.send(Message::Text(reply.to_string().into())).await.unwrap();
    }
}

struct Setup {
    tools: AlidianTools,
    engine: Arc<Mutex<Engine>>,
    config: Arc<Config>,
}

async fn setup(name: &str, port: u16) -> Setup {
    let config = config(name, port);
    let link = Link::start(config.clone(), "Claude Code".into()).await;
    let engine: Arc<Mutex<Engine>> = Arc::default();
    tokio::spawn(pretend(port, engine.clone()));
    for _ in 0..100 {
        if link.page().is_some_and(|p| p.protocol == PROTOCOL) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Setup { tools: AlidianTools::new(link, config.clone()), engine, config }
}

fn ctx() -> Ctx {
    Ctx { client: "Claude Code".into(), session: 1, progress: Arc::new(|_, _| {}), cancel: Cancel::new() }
}

async fn call(t: &AlidianTools, name: &str, args: Value) -> Result<String, String> {
    let content = t.call(name, args, ctx()).await?;
    Ok(content.iter().map(|c| match c {
        Content::Text(t) => t.clone(),
        Content::Image { png } => format!("[image {} bytes]", png.len()),
    }).collect::<Vec<_>>().join("\n"))
}

fn tools_seen(engine: &Arc<Mutex<Engine>>) -> Vec<String> {
    engine.lock().unwrap().seen.iter().map(|(t, a)| if t == "run" { format!("run {}", a["id"].as_str().unwrap_or("")) } else { t.clone() }).collect()
}

#[tokio::test]
async fn status_without_a_tab_says_how_to_connect() {
    let config = config("notab", 48201);
    let link = Link::start(config.clone(), "Claude Code".into()).await;
    let tools = AlidianTools::new(link, config);
    let said = call(&tools, "alidian_status", json!({})).await.unwrap();
    assert!(said.contains("No Alidian tab is connected") && said.contains("Allow agents"), "{said}");
    assert!(said.contains("Alidian"), "and names the folder");
}

#[tokio::test]
async fn status_answers_even_when_the_tab_refuses() {
    let s = setup("refuses", 48219).await;
    s.engine.lock().unwrap().refuse = Some("Agents are not allowed in this Alidian tab: the user can switch on Allow agents in the Agents panel.".into());
    let said = call(&s.tools, "alidian_status", json!({})).await.expect("status always answers");
    let v: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(v["connected"], true);
    assert_eq!(v["ready"], false);
    assert!(v["how"].as_str().unwrap().contains("Allow agents"), "{said}");
    assert!(v["folders"].is_array());
    // Other tools still say the refusal as an error.
    assert!(call(&s.tools, "alidian_read", json!({ "topic": "scene" })).await.unwrap_err().contains("not allowed"));
}

#[tokio::test]
async fn status_answers_when_the_tab_says_something_odd() {
    let s = setup("oddstate", 48218).await;
    s.engine.lock().unwrap().odd_state = true;
    let said = call(&s.tools, "alidian_status", json!({})).await.expect("status always answers");
    let v: Value = serde_json::from_str(&said).unwrap();
    assert_eq!(v["connected"], true);
    assert_eq!(v["state"], json!([1, 2, 3]));
}

#[tokio::test]
async fn every_tool_has_a_schema_that_refuses_unknown_arguments() {
    let s = setup("schema", 48202).await;
    let list = s.tools.list();
    let names: Vec<&str> = list.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 14, "{names:?}");
    for t in list.as_array().unwrap() {
        assert_eq!(t["inputSchema"]["type"], "object", "{}", t["name"]);
        assert_eq!(t["inputSchema"]["additionalProperties"], false, "{}", t["name"]);
        assert!(t["description"].as_str().unwrap().len() > 20);
        let why = call(&s.tools, t["name"].as_str().unwrap(), json!({ "nonsense": 1 })).await.unwrap_err();
        assert!(why.contains("nonsense"), "{}: {why}", t["name"]);
    }
    assert!(call(&s.tools, "alidian_fly", json!({})).await.unwrap_err().contains("alidian_status"));
    assert!(s.tools.instructions().contains("alidian_wait"));
    assert_eq!(s.tools.prompts().as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn run_takes_a_checkpoint_first_when_the_project_changed() {
    let s = setup("checkpoint", 48203).await;
    let said = call(&s.tools, "alidian_run", json!({ "id": "measure.add", "args": { "kind": "point", "points": [[1, 2, 3]] } })).await.unwrap();
    assert!(said.contains("Ran measure.add"), "{said}");
    // The tab is asked for its revision first: the project as it is now.
    assert_eq!(tools_seen(&s.engine), ["state", "checkpoint", "run measure.add"], "a checkpoint before the first change");
    call(&s.tools, "alidian_run", json!({ "id": "analysis.dtm" })).await.unwrap();
    assert_eq!(tools_seen(&s.engine)[3..], ["state", "checkpoint", "run analysis.dtm"], "the project changed since: another");
    // Nothing changed since the last: no new checkpoint.
    call(&s.tools, "alidian_run", json!({ "id": "view.top" })).await.unwrap();
    call(&s.tools, "alidian_run", json!({ "id": "view.iso" })).await.unwrap();
    let seen = tools_seen(&s.engine);
    assert_eq!(seen.iter().filter(|t| *t == "checkpoint").count(), 3, "{seen:?}");
    let listed = call(&s.tools, "alidian_checkpoint", json!({ "action": "list" })).await.unwrap();
    let list: Value = serde_json::from_str(&listed).unwrap();
    assert_eq!(list["checkpoints"].as_array().unwrap().len(), 3);
    assert!(s.config.home.join("checkpoints").is_dir());
}

#[tokio::test]
async fn open_reads_inside_the_folder_and_sends_the_bytes() {
    let s = setup("open", 48204).await;
    std::fs::write(s.config.home.join("site.las"), b"LASF-the-cloud").unwrap();
    let said = call(&s.tools, "alidian_open", json!({ "path": "site.las" })).await.unwrap();
    assert!(said.contains("alidian_wait"), "{said}");
    assert_eq!(s.engine.lock().unwrap().opened, vec![("site.las".to_string(), b"LASF-the-cloud".to_vec())]);
    // Each file goes with the time it was last changed, so the tab can keep
    // a large cloud's index between openings of the same file.
    let listed = s.engine.lock().unwrap().seen.iter().rev().find(|(t, _)| t == "open").map(|(_, a)| a["files"][0].clone()).unwrap();
    let changed = std::fs::metadata(s.config.home.join("site.las")).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    assert_eq!(listed["modified"].as_u64(), Some(changed), "{listed}");
    // A folder sends its files with their places in it.
    let drive = s.config.home.join("drive");
    std::fs::create_dir_all(drive.join("velodyne")).unwrap();
    std::fs::write(drive.join("velodyne").join("0001.bin"), b"points").unwrap();
    std::fs::write(drive.join("calib.txt"), b"calib").unwrap();
    call(&s.tools, "alidian_open", json!({ "path": "drive" })).await.unwrap();
    let names: Vec<String> = s.engine.lock().unwrap().opened.iter().map(|(n, _)| n.clone()).collect();
    assert!(names.contains(&"drive/velodyne/0001.bin".to_string()) && names.contains(&"drive/calib.txt".to_string()), "{names:?}");
    // Outside the folders: refused before anything is sent.
    let before = s.engine.lock().unwrap().seen.len();
    assert!(call(&s.tools, "alidian_open", json!({ "path": "/etc/passwd" })).await.unwrap_err().contains("outside"));
    assert_eq!(s.engine.lock().unwrap().seen.len(), before);
}

#[tokio::test]
async fn save_writes_what_the_engine_made_and_never_overwrites() {
    let s = setup("save", 48205).await;
    let said = call(&s.tools, "alidian_save", json!({ "what": "measurements" })).await.unwrap();
    let path = s.config.home.join("alidian-measurements.csv");
    assert!(said.contains(&path.display().to_string()), "{said}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "name,value\nDistance 1,5.000 m\n");
    call(&s.tools, "alidian_save", json!({ "what": "measurements" })).await.unwrap();
    assert!(s.config.home.join("alidian-measurements (2).csv").is_file(), "the first is kept");
    call(&s.tools, "alidian_save", json!({ "what": "measurements", "path": "out/m.csv" })).await.unwrap();
    assert!(s.config.home.join("out").join("m.csv").is_file());
    call(&s.tools, "alidian_save", json!({ "what": "label-files", "kind": "classes" })).await.unwrap();
    assert_eq!(std::fs::read(s.config.home.join("alidian-classes-labels.zip")).unwrap(), b"PK\x03\x04");
    assert!(call(&s.tools, "alidian_save", json!({ "what": "measurements", "path": "../escape.csv" })).await.unwrap_err().contains("outside"));
    assert!(call(&s.tools, "alidian_save", json!({ "what": "sculpture" })).await.unwrap_err().contains("measurements"));
}

#[tokio::test]
async fn save_takes_bytes_the_page_made() {
    let s = setup("pagesave", 48206).await;
    call(&s.tools, "alidian_save", json!({ "what": "cloud", "format": "las", "path": "exports" })).await.unwrap();
    assert_eq!(std::fs::read(s.config.home.join("exports").join("yard-export.las")).unwrap(), b"BYTES-OF-THE-PAGE");
    let incoming = s.config.home.join(".incoming");
    let left = std::fs::read_dir(&incoming).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0, "nothing is left in the incoming folder");
}

#[tokio::test]
async fn look_returns_a_picture_and_the_marks() {
    let s = setup("look", 48207).await;
    let content = s.tools.call("alidian_look", json!({ "marks": true }), ctx()).await.unwrap();
    let png = content.iter().find_map(|c| match c {
        Content::Image { png } => Some(png.clone()),
        _ => None,
    });
    assert_eq!(png.unwrap(), b"\x89PNG-picture");
    let text: String = content.iter().filter_map(|c| match c {
        Content::Text(t) => Some(t.clone()),
        _ => None,
    }).collect();
    assert!(text.contains("1: box Car 1 (car)"), "{text}");
}

#[tokio::test]
async fn pointer_and_key_take_a_checkpoint_first() {
    let s = setup("pointer", 48208).await;
    call(&s.tools, "alidian_pointer", json!({ "action": "click", "at": { "world": [1, 2, 3] } })).await.unwrap();
    call(&s.tools, "alidian_key", json!({ "chord": "Ctrl+Z" })).await.unwrap();
    assert_eq!(tools_seen(&s.engine), ["state", "checkpoint", "pointer", "state", "checkpoint", "key"]);
}

#[tokio::test]
async fn wait_reports_progress_and_ends_when_idle() {
    let s = setup("wait", 48209).await;
    s.engine.lock().unwrap().busy = 3;
    let seen: Arc<Mutex<Vec<(f64, String)>>> = Arc::default();
    let progress = {
        let seen = seen.clone();
        Arc::new(move |v: f64, n: &str| seen.lock().unwrap().push((v, n.to_string())))
    };
    let said = s.tools.call("alidian_wait", json!({}), Ctx { client: "A".into(), session: 1, progress, cancel: Cancel::new() }).await.unwrap();
    assert!(matches!(&said[0], Content::Text(t) if t.contains("Nothing is running")));
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|(v, n)| (*v - 0.4).abs() < 1e-9 && n.contains("Classify 40%")), "{seen:?}");
}

#[tokio::test]
async fn wait_times_out_saying_how_far_and_ends_at_stop() {
    let s = setup("waitout", 48210).await;
    s.engine.lock().unwrap().busy = 1000;
    let why = call(&s.tools, "alidian_wait", json!({ "seconds": 1 })).await.unwrap_err();
    assert!(why.contains("Classify 40%") && why.contains("still"), "{why}");
    s.engine.lock().unwrap().stopped = true;
    let why = call(&s.tools, "alidian_wait", json!({ "seconds": 5 })).await.unwrap_err();
    assert!(why.contains("Stopped"), "{why}");
}

#[tokio::test]
async fn query_asks_then_waits_for_the_answer() {
    let s = setup("query", 48211).await;
    let said = call(&s.tools, "alidian_query", json!({ "ask": { "query": "classes" } })).await.unwrap();
    assert!(said.contains("566"), "{said}");
    assert_eq!(tools_seen(&s.engine), ["run query.ask", "answer"], "a query takes no checkpoint");
}

#[tokio::test]
async fn a_recipe_runs_and_waits_for_its_end() {
    let s = setup("recipe", 48212).await;
    s.engine.lock().unwrap().recipe_polls = 2;
    let said = call(&s.tools, "alidian_recipe", json!({ "action": "run", "name": "Topo survey" })).await.unwrap();
    assert!(said.contains("Topo survey") && said.contains("done"), "{said}");
    assert!(tools_seen(&s.engine).contains(&"run recipe.run".to_string()));
}

#[tokio::test]
async fn a_recipe_runs_over_files_saving_each_ones_results() {
    let s = setup("recipefiles", 48213).await;
    std::fs::write(s.config.home.join("a.las"), b"A").unwrap();
    std::fs::write(s.config.home.join("b.las"), b"B").unwrap();
    let said = call(&s.tools, "alidian_recipe", json!({ "action": "run", "name": "Topo survey", "files": ["a.las", "b.las"], "save": ["measurements"] })).await.unwrap();
    assert!(said.contains("a.las") && said.contains("b.las"), "{said}");
    assert!(s.config.home.join("out").join("a").join("alidian-measurements.csv").is_file());
    assert!(s.config.home.join("out").join("b").join("alidian-measurements.csv").is_file());
    let seen = tools_seen(&s.engine);
    assert_eq!(seen.iter().filter(|t| *t == "open").count(), 2);
    assert_eq!(seen.iter().filter(|t| *t == "run scene.close").count(), 2, "each file is closed after: {seen:?}");
}

#[tokio::test]
async fn recipes_are_mirrored_to_files() {
    let s = setup("mirror", 48214).await;
    call(&s.tools, "alidian_recipe", json!({ "action": "list" })).await.unwrap();
    let file = s.config.home.join("recipes").join("Mine.json");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(kept["steps"][0]["run"], "analysis.dtm");
    assert!(!s.config.home.join("recipes").join("Topo survey.json").exists(), "built-in ones are not");
    // A recipe file can be brought in.
    std::fs::write(s.config.home.join("recipes").join("Other.json"), json!({ "name": "Other", "steps": [{ "run": "view.top" }] }).to_string()).unwrap();
    call(&s.tools, "alidian_recipe", json!({ "action": "save", "path": "recipes/Other.json" })).await.unwrap();
    let last = s.engine.lock().unwrap().seen.last().cloned().unwrap();
    assert_eq!(last.1["id"], "recipe.save");
    assert_eq!(last.1["args"]["recipe"]["name"], "Other");
}

#[tokio::test]
async fn checkpoints_are_listed_and_restored() {
    let s = setup("restore", 48215).await;
    call(&s.tools, "alidian_checkpoint", json!({ "action": "save" })).await.unwrap();
    let list: Value = serde_json::from_str(&call(&s.tools, "alidian_checkpoint", json!({ "action": "list" })).await.unwrap()).unwrap();
    let id = list["checkpoints"][0]["id"].as_str().unwrap().to_string();
    let said = call(&s.tools, "alidian_checkpoint", json!({ "action": "restore", "id": id })).await.unwrap();
    assert!(said.contains("restored"), "{said}");
    let last = s.engine.lock().unwrap().seen.last().cloned().unwrap();
    assert_eq!(last.0, "restore");
    assert!(last.1["project"].as_str().unwrap().contains("\"alidian\""));
    assert!(call(&s.tools, "alidian_checkpoint", json!({ "action": "restore", "id": "../../etc" })).await.is_err());
}

#[test]
fn the_store_keeps_the_newest_100_and_skips_the_same() {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(dir.clone());
    assert!(store.save("first", "{\"a\":1}", "[]").unwrap().is_some());
    assert!(store.save("same", "{\"a\":1}", "[]").unwrap().is_none(), "the same content is skipped");
    for i in 0..105 {
        store.save("n", &format!("{{\"a\":{i}}}"), "[]").unwrap();
    }
    let list = store.list();
    assert_eq!(list.len(), 100);
    let newest = &list[0];
    let (project, clips) = store.read(newest["id"].as_str().unwrap()).unwrap();
    assert_eq!(project, "{\"a\":104}");
    assert_eq!(clips, "[]");
}

fn newest_project(s: &Setup) -> String {
    let store = Store::new(s.config.home.join("checkpoints"));
    let id = store.list()[0]["id"].as_str().unwrap().to_string();
    store.read(&id).unwrap().0
}

#[tokio::test]
async fn a_change_made_by_hand_since_the_last_checkpoint_is_kept_before_the_next_change() {
    let s = setup("byhand", 48240).await;
    call(&s.tools, "alidian_run", json!({ "id": "measure.add", "args": {} })).await.unwrap();
    call(&s.tools, "alidian_run", json!({ "id": "view.fit" })).await.unwrap();
    assert!(newest_project(&s).contains("\"rev\":1"), "{}", newest_project(&s));
    // The user changes the project by hand; this program does not see it.
    s.engine.lock().unwrap().rev += 1;
    call(&s.tools, "alidian_run", json!({ "id": "measure.clear" })).await.unwrap();
    assert!(newest_project(&s).contains("\"rev\":2"), "the user's change is kept before the agent's: {}", newest_project(&s));
}

#[tokio::test]
async fn an_oversized_call_is_refused_before_it_is_sent() {
    let s = setup("oversized", 48241).await;
    let before = s.engine.lock().unwrap().seen.len();
    let pad = "x".repeat(9 << 20);
    let err = call(&s.tools, "alidian_run", json!({ "id": "draw.add", "args": { "name": pad } })).await.unwrap_err();
    assert!(err.contains("too large"), "{err}");
    assert_eq!(s.engine.lock().unwrap().seen.len(), before, "nothing reached the tab");
}

#[tokio::test]
async fn recipe_over_files_saves_into_a_folder_per_file_and_always_closes() {
    let s = setup("recipeclose", 48242).await;
    std::fs::write(s.config.home.join("site.2024.las"), b"A").unwrap();
    let said = call(&s.tools, "alidian_recipe", json!({ "action": "run", "name": "Topo survey", "files": ["site.2024.las"], "save": ["measurements", "bogus"] })).await.unwrap();
    assert!(s.config.home.join("out").join("site.2024").join("alidian-measurements.csv").is_file(), "{said}");
    assert!(said.contains("failed"), "the save that failed is said: {said}");
    let closes = tools_seen(&s.engine).iter().filter(|t| *t == "run scene.close").count();
    assert_eq!(closes, 1, "the file is closed even when a save failed");
    // A close the tab refuses is said, not dropped.
    s.engine.lock().unwrap().refuse_close = true;
    let said = call(&s.tools, "alidian_recipe", json!({ "action": "run", "name": "Topo survey", "files": ["site.2024.las"], "save": ["measurements"] })).await.unwrap();
    assert!(said.contains("left open"), "{said}");
}

#[tokio::test]
async fn checkpoints_and_saved_files_can_come_as_bytes() {
    let s = setup("asbytes", 48243).await;
    s.engine.lock().unwrap().as_bytes = true;
    call(&s.tools, "alidian_checkpoint", json!({ "action": "save" })).await.unwrap();
    assert!(newest_project(&s).contains("\"as\":\"bytes\""), "{}", newest_project(&s));
    let said = call(&s.tools, "alidian_save", json!({ "what": "measurements" })).await.unwrap();
    assert_eq!(std::fs::read_to_string(s.config.home.join("alidian-measurements.csv")).unwrap(), "name,value\nDistance 1,5.000 m\n", "{said}");
}

#[test]
fn the_store_keeps_checkpoints_within_a_size_budget_and_the_newest_always() {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-store-budget-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // A budget of 5 KB: each checkpoint here is about 1 KB.
    let store = Store::with_budget(dir.clone(), 100, 5_000);
    for i in 0..12 {
        store.save("n", &format!("{{\"a\":{i},\"pad\":\"{}\"}}", "x".repeat(900)), "[]").unwrap();
    }
    let list = store.list();
    assert!(list.len() <= 5 && list.len() >= 3, "{}", list.len());
    let total: u64 = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.metadata().unwrap().len()).sum();
    assert!(total <= 5_000, "{total}");
    assert!(store.read(list[0]["id"].as_str().unwrap()).unwrap().0.contains("\"a\":11"), "the newest is kept");
    // One larger than the whole budget: still kept, alone.
    store.save("big", &format!("{{\"pad\":\"{}\"}}", "y".repeat(9_000)), "[]").unwrap();
    let list = store.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["note"], "big");
    assert_eq!(alidian_mcp::checkpoint::KEPT_BYTES, 1 << 30, "a gigabyte by default");
}

#[test]
fn checkpoints_saved_at_the_same_instant_by_two_programs_are_both_kept() {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-store-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for round in 0..6 {
        let start = std::sync::Arc::new(std::sync::Barrier::new(8));
        let saves: Vec<_> = (0..8)
            .map(|i| {
                let dir = dir.clone();
                let start = start.clone();
                std::thread::spawn(move || {
                    let store = Store::new(dir);
                    start.wait();
                    store.save("n", &format!("{{\"round\":{round},\"program\":{i}}}"), "[]").unwrap().is_some()
                })
            })
            .collect();
        let kept = saves.into_iter().map(|s| s.join().unwrap()).filter(|k| *k).count();
        let listed = Store::new(dir.clone()).list().len();
        assert_eq!(kept, 8);
        assert_eq!(listed, (round + 1) * 8, "round {round}: every checkpoint said kept is there ({kept} said kept, {listed} listed)");
    }
}

#[test]
fn listing_checkpoints_reads_only_their_heads() {
    let dir = std::env::temp_dir().join(format!("alidian-mcp-store-heads-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(dir.clone());
    store.save("before measuring", "{\"alidian\":\"project\"}", "[]").unwrap();
    // Damage everything after the head: the listing still says what it is.
    let file = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap().path();
    let text = std::fs::read_to_string(&file).unwrap();
    let head = text.split('\n').next().unwrap().to_string();
    std::fs::write(&file, format!("{head}\n{{\"project\": not json")).unwrap();
    let list = store.list();
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0]["note"], "before measuring");
    assert!(store.read(list[0]["id"].as_str().unwrap()).is_err(), "reading it says it is damaged");
}

#[tokio::test]
async fn a_recipe_file_larger_than_a_megabyte_is_refused_unread() {
    let s = setup("bigrecipe", 48244).await;
    std::fs::write(s.config.home.join("scan.las"), vec![b'x'; (1 << 20) + 1]).unwrap();
    let why = call(&s.tools, "alidian_recipe", json!({ "action": "save", "path": "scan.las" })).await.unwrap_err();
    assert!(why.contains("1 MB"), "{why}");
}

#[tokio::test]
async fn a_save_that_fails_after_the_bytes_came_leaves_nothing_behind() {
    let s = setup("failsave", 48245).await;
    let why = call(&s.tools, "alidian_save", json!({ "what": "cloud", "format": "las", "path": "exports/view." })).await.unwrap_err();
    assert!(why.contains("dot"), "{why}");
    let left = std::fs::read_dir(s.config.home.join(".incoming")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0, "the bytes the page sent are not left in the incoming folder");
}

async fn tab_is(link: &Link, tab: Option<&str>) {
    for _ in 0..150 {
        let now = link.page();
        if now.as_ref().map(|p| p.tab.as_str()) == tab && now.as_ref().is_none_or(|p| p.protocol == PROTOCOL) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the tab never became {tab:?}");
}

#[tokio::test]
async fn a_different_tab_taking_over_is_said_before_a_call_lands_on_it() {
    let config = config("takeover", 48246);
    let link = Link::start(config.clone(), "Claude Code".into()).await;
    let tools = AlidianTools::new(link.clone(), config.clone());
    let first: Arc<Mutex<Engine>> = Arc::default();
    let one = tokio::spawn(pretend_as(48246, first.clone(), "tab-one"));
    tab_is(&link, Some("tab-one")).await;
    call(&tools, "alidian_read", json!({ "topic": "scene" })).await.unwrap();
    // That tab closes; another opens Alidian and connects.
    one.abort();
    tab_is(&link, None).await;
    let second: Arc<Mutex<Engine>> = Arc::default();
    tokio::spawn(pretend_as(48246, second.clone(), "tab-two"));
    tab_is(&link, Some("tab-two")).await;
    let why = call(&tools, "alidian_read", json!({ "topic": "scene" })).await.unwrap_err();
    assert!(why.contains("different Alidian tab"), "{why}");
    assert!(second.lock().unwrap().seen.is_empty(), "the call did not land on the other tab");
    // Said once: the next call goes on.
    call(&tools, "alidian_read", json!({ "topic": "scene" })).await.unwrap();
    link.stop();
}

#[tokio::test]
async fn alidian_status_says_a_different_tab_took_over() {
    let config = config("takeover2", 48247);
    let link = Link::start(config.clone(), "Claude Code".into()).await;
    let tools = AlidianTools::new(link.clone(), config.clone());
    let one = tokio::spawn(pretend_as(48247, Arc::default(), "tab-one"));
    tab_is(&link, Some("tab-one")).await;
    call(&tools, "alidian_status", json!({})).await.unwrap();
    one.abort();
    tab_is(&link, None).await;
    tokio::spawn(pretend_as(48247, Arc::default(), "tab-two"));
    tab_is(&link, Some("tab-two")).await;
    let said = call(&tools, "alidian_status", json!({})).await.unwrap();
    assert!(said.contains("different Alidian tab"), "{said}");
    call(&tools, "alidian_read", json!({ "topic": "scene" })).await.unwrap();
    link.stop();
}
