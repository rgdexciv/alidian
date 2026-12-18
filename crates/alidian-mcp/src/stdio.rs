//! MCP over stdio: one JSON message a line in, one a line out. Lines longer
//! than 64 MB are refused without ending the server. Nothing but protocol
//! goes to stdout; what the program says goes to stderr.

use crate::mcp::{error, McpSession, Server};
use crate::wire::MOST_MESSAGE;
use serde_json::Value;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// Serve MCP over a pair of byte streams until the input ends.
pub async fn serve_lines<R, W>(server: Arc<Server>, read: R, write: W)
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (out, mut rx) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        let mut write = write;
        while let Some(v) = rx.recv().await {
            let mut line = v.to_string();
            line.push('\n');
            if write.write_all(line.as_bytes()).await.is_err() || write.flush().await.is_err() {
                break;
            }
        }
    });
    let session = McpSession::new();
    let mut read = BufReader::with_capacity(1 << 16, read);
    let mut line: Vec<u8> = Vec::new();
    loop {
        line.clear();
        // Read one line, keeping at most MOST_MESSAGE bytes of it.
        let mut too_long = false;
        let mut ended = false;
        loop {
            let (done, used) = {
                let Ok(buf) = read.fill_buf().await else {
                    ended = true;
                    break;
                };
                if buf.is_empty() {
                    ended = true;
                    break;
                }
                match buf.iter().position(|b| *b == b'\n') {
                    Some(at) => {
                        if !too_long && line.len() + at <= MOST_MESSAGE {
                            line.extend_from_slice(&buf[..at]);
                        } else {
                            too_long = true;
                        }
                        (true, at + 1)
                    }
                    None => {
                        if !too_long && line.len() + buf.len() <= MOST_MESSAGE {
                            line.extend_from_slice(buf);
                        } else {
                            too_long = true;
                            line.clear();
                        }
                        (false, buf.len())
                    }
                }
            };
            read.consume(used);
            if done {
                break;
            }
        }
        if too_long {
            let _ = out.send(error(&Value::Null, -32700, "The message is larger than 64 MB."));
        } else if !line.iter().all(u8::is_ascii_whitespace) {
            match serde_json::from_slice::<Value>(&line) {
                Ok(message) => server.handle(&session, message, out.clone()).await,
                Err(e) => {
                    let _ = out.send(error(&Value::Null, -32700, &format!("The message is not JSON: {e}.")));
                }
            }
        }
        if ended {
            break;
        }
    }
    drop(out);
    let _ = writer.await;
}

/// Serve MCP over this program's stdin and stdout.
pub async fn serve_stdio(server: Arc<Server>) {
    serve_lines(server, tokio::io::stdin(), tokio::io::stdout()).await;
}
