//! `alidian-mcp doctor`: what works and what does not, in plain words.

use crate::config::Config;
use crate::hub::Link;
use crate::wire::{no_progress, Call, Cancel, PROTOCOL};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// Each line: whether it is well, and what to say.
pub async fn doctor(config: &Arc<Config>) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let probe = config.home.join(".doctor-check");
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            out.push((true, format!("The folder {} is ready: agents' files go there.", config.home.display())));
        }
        Err(e) => out.push((false, format!("The folder {} cannot be written: {e}.", config.home.display()))),
    }
    for w in &config.warnings {
        out.push((false, w.clone()));
    }
    for extra in config.folders.iter().skip(1) {
        out.push((true, format!("Agents may also use {}.", extra.display())));
    }
    if std::net::TcpListener::bind(("127.0.0.1", config.port)).is_ok() {
        out.push((true, format!("No alidian-mcp is running yet on port {}: one starts when an agent uses Alidian.", config.port)));
        out.push((true, "Open Alidian, press Let an AI agent work here (or switch on Allow agents in its Agents panel), then start your agent.".into()));
        return out;
    }
    let link = Link::start(config.clone(), "alidian-mcp doctor".into()).await;
    if !link.is_peer() {
        link.stop();
        out.push((false, format!("Port {} is held by another program: choose another with --port, and the same one in Alidian's Agents panel.", config.port)));
        return out;
    }
    out.push((true, format!("An alidian-mcp holds port {}.", config.port)));
    let mut page = None;
    for _ in 0..30 {
        page = link.page();
        if page.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    match page {
        None => out.push((false, crate::wire::NO_PAGE.to_string())),
        Some(p) if p.protocol != 0 && p.protocol != PROTOCOL => out.push((false, format!("The Alidian tab speaks link protocol {}, this alidian-mcp {PROTOCOL}: update the older one.", p.protocol))),
        Some(p) => {
            out.push((true, format!("An Alidian tab is connected (Alidian {}{}).", p.version, if p.hidden { ", hidden: it keeps working" } else { "" })));
            let call = Call { agent: "alidian-mcp doctor".into(), who: "doctor".into(), tool: "state".into(), args: json!({}), files: Vec::new() };
            match tokio::time::timeout(Duration::from_secs(5), link.call(call, no_progress(), Cancel::new())).await {
                Err(_) => out.push((false, "The Alidian tab did not answer within 5 seconds.".into())),
                Ok(Err(why)) => out.push((false, why)),
                Ok(Ok(reply)) if reply.value["ok"] == false => out.push((false, reply.value["error"].as_str().unwrap_or("The tab refused.").to_string())),
                Ok(Ok(reply)) => {
                    let state = &reply.value["value"];
                    if state["stopped"] == true {
                        out.push((false, "Agents are stopped in the Agents panel: press Resume there.".into()));
                    } else {
                        out.push((true, format!("Agents may: {}.", state["level"].as_str().unwrap_or("?"))));
                    }
                }
            }
        }
    }
    link.stop();
    out
}
