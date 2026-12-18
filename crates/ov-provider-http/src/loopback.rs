//! A loopback HTTP server that answers requests with fixture exchanges, in
//! order, and keeps what it was sent. Nothing leaves the computer. For the
//! adapters' tests only (feature `loopback`).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the server answers to one request.
#[derive(Clone, Debug)]
pub enum Reply {
    Body {
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
    },
    /// Headers, then nothing until the connection is dropped.
    Stall,
}

impl Reply {
    /// A streamed answer (`text/event-stream`).
    pub fn stream(body: String) -> Self {
        Reply::Body {
            status: 200,
            headers: vec![("Content-Type".into(), "text/event-stream".into())],
            body,
        }
    }

    pub fn json(status: u16, body: String) -> Self {
        Reply::Body {
            status,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body,
        }
    }
}

pub struct Server {
    /// `http://127.0.0.1:<port>` and the path given to [`serve`].
    pub endpoint: String,
    /// Each request as it arrived: head and body.
    pub requests: Arc<Mutex<Vec<String>>>,
    _runtime: tokio::runtime::Runtime,
}

impl Server {
    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().map(|r| r.clone()).unwrap_or_default()
    }
}

/// The body of a request as JSON.
pub fn body_of(raw: &str) -> serde_json::Value {
    let body = raw.split("\r\n\r\n").nth(1).unwrap_or("");
    serde_json::from_str(body).unwrap_or(serde_json::Value::Null)
}

/// Starts a server whose endpoint ends in `path` (e.g. `/v1`).
pub fn serve(path: &str, replies: Vec<Reply>) -> std::io::Result<Server> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
    let endpoint = format!("http://{}{path}", listener.local_addr()?);
    let requests: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = requests.clone();
    runtime.spawn(async move {
        let mut replies = replies.into_iter();
        while let Ok((mut socket, _)) = listener.accept().await {
            let Some(reply) = replies.next() else { break };
            let mut buffer = vec![];
            let mut chunk = [0u8; 8192];
            // The head, then the body by its length.
            loop {
                let n = socket.read(&mut chunk).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buffer).to_string();
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let length = text[..head_end]
                        .lines()
                        .find_map(|l| {
                            l.to_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if buffer.len() >= head_end + 4 + length {
                        break;
                    }
                }
            }
            if let Ok(mut seen) = seen.lock() {
                seen.push(String::from_utf8_lossy(&buffer).to_string());
            }
            match reply {
                Reply::Body {
                    status,
                    headers,
                    body,
                } => {
                    let mut head = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(body.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
                Reply::Stall => {
                    let _ = socket
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n")
                        .await;
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            }
        }
    });
    Ok(Server {
        endpoint,
        requests,
        _runtime: runtime,
    })
}
