use alidian_mcp::cli::{configure, help, parse, Command};
use alidian_mcp::hub::Link;
use alidian_mcp::install::{install, uninstall, Env};
use alidian_mcp::mcp::Server;
use alidian_mcp::tools::AlidianTools;
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Double-clicked by a person (agents start it through pipes): set it up.
    if alidian_mcp::setup::double_clicked(&args, std::io::IsTerminal::is_terminal(&std::io::stdin())) {
        let from = std::env::current_exe().unwrap_or_default();
        let to = alidian_mcp::setup::lasting_place(cfg!(windows), std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(Into::into), alidian_mcp::config::home_dir());
        let code = alidian_mcp::setup::welcome(&mut std::io::stdin().lock(), &mut std::io::stdout(), Env::here, &from, to);
        std::process::exit(code);
    }
    let command = match parse(&args) {
        Ok(c) => c,
        Err(why) => {
            eprintln!("{why}");
            std::process::exit(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(r) => r,
        Err(e) => {
            eprintln!("alidian-mcp could not start: {e}.");
            std::process::exit(1);
        }
    };
    let code = runtime.block_on(run(command));
    std::process::exit(code);
}

async fn run(command: Command) -> i32 {
    match command {
        Command::Help => {
            println!("{}", help());
            0
        }
        Command::Version => {
            println!("alidian-mcp {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Command::Install(only, _) | Command::Uninstall(only, _) if std::env::current_exe().is_err() => {
            let _ = only;
            eprintln!("alidian-mcp could not find itself on disk.");
            1
        }
        Command::Install(only, _) => {
            let exe = std::env::current_exe().unwrap_or_default();
            for o in install(&Env::here(exe), &only) {
                println!("{}: {}", o.agent, o.said);
            }
            println!("Then open Alidian and press Let an AI agent work here (or switch on Allow agents in its Agents panel).");
            0
        }
        Command::Uninstall(only, _) => {
            let exe = std::env::current_exe().unwrap_or_default();
            for o in uninstall(&Env::here(exe), &only) {
                println!("{}: {}", o.agent, o.said);
            }
            0
        }
        Command::Doctor(o) => match configure(&o) {
            Ok(c) => {
                let mut well = true;
                for (ok, said) in alidian_mcp::doctor::doctor(&Arc::new(c)).await {
                    well &= ok;
                    println!("{} {said}", if ok { "ok " } else { "!! " });
                }
                i32::from(!well)
            }
            Err(why) => {
                eprintln!("{why}");
                1
            }
        },
        Command::Serve(o) => {
            let config = match configure(&o) {
                Ok(c) => Arc::new(c),
                Err(why) => {
                    eprintln!("{why}");
                    return 1;
                }
            };
            for w in &config.warnings {
                eprintln!("alidian-mcp: {w}");
            }
            let link = Link::start(config.clone(), "An agent".into()).await;
            let server = Arc::new(Server::new(Arc::new(AlidianTools::new(link.clone(), config.clone()))));
            if o.http {
                match alidian_mcp::http::serve_http(server.clone(), config.clone()).await {
                    Ok(addr) => eprintln!("alidian-mcp: MCP over HTTP at http://{addr}/mcp/{} (point your tunnel there; keep the address secret).", config.secret),
                    Err(why) => {
                        eprintln!("alidian-mcp: {why}");
                        return 1;
                    }
                }
            }
            alidian_mcp::stdio::serve_stdio(server).await;
            if o.http {
                // Served over HTTP too: keep running when stdin ends.
                std::future::pending::<()>().await;
            }
            link.stop();
            0
        }
    }
}
