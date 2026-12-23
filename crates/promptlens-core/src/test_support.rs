//! Shared HTTP/1.1 keep-alive test server used across `promptlens-core` and `promptlens-app`.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Behavior when the server's queued replies are exhausted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueExhaustion {
    /// Repeat the last queued reply indefinitely (or an empty 200 JSON body if the queue was empty).
    RepeatLast,
    /// Close the connection cleanly once all queued replies have been served.
    Close,
}

/// A scripted HTTP/1.1 keep-alive reply.
#[derive(Debug, Clone)]
pub struct KeepAliveReply {
    pub status: u16,
    pub body: String,
    pub location: Option<String>,
    pub delay: Duration,
}

impl KeepAliveReply {
    #[must_use]
    pub fn ok(body: &str) -> Self {
        Self {
            status: 200,
            body: body.to_string(),
            location: None,
            delay: Duration::ZERO,
        }
    }

    #[must_use]
    pub fn redirect(location: String) -> Self {
        Self {
            status: 302,
            body: r#"{"error":{"message":"redirected"}}"#.to_string(),
            location: Some(location),
            delay: Duration::ZERO,
        }
    }

    #[must_use]
    pub fn slow(body: &str, delay: Duration) -> Self {
        Self {
            status: 200,
            body: body.to_string(),
            location: None,
            delay,
        }
    }
}

/// Handle to a running local HTTP/1.1 keep-alive test server.
pub struct KeepAliveServer {
    pub base: String,
    pub connections: Arc<AtomicUsize>,
    pub requests: Arc<Mutex<Vec<String>>>,
}

/// Spawns a local TCP HTTP/1.1 keep-alive test server serving `responses`.
#[must_use]
pub fn serve_keep_alive(
    responses: Vec<KeepAliveReply>,
    exhaustion: QueueExhaustion,
) -> KeepAliveServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind keep-alive test listener");
    let base = format!(
        "http://{}",
        listener.local_addr().expect("keep-alive local_addr")
    );
    let connections = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let queue = Arc::new(Mutex::new(VecDeque::from(responses)));
    let conn_count = Arc::clone(&connections);
    let req_log = Arc::clone(&requests);

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            conn_count.fetch_add(1, Ordering::SeqCst);
            let queue = Arc::clone(&queue);
            let req_log = Arc::clone(&req_log);
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut acc = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let header_end = loop {
                        if let Some(p) = acc.windows(4).position(|w| w == b"\r\n\r\n") {
                            break Some(p + 4);
                        }
                        match stream.read(&mut buf) {
                            Ok(0) | Err(_) => break None,
                            Ok(n) => acc.extend_from_slice(&buf[..n]),
                        }
                    };
                    let Some(end) = header_end else { break };
                    let head = String::from_utf8_lossy(&acc[..end]).to_string();
                    let content_len = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    while acc.len() < end + content_len {
                        match stream.read(&mut buf) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => acc.extend_from_slice(&buf[..n]),
                        }
                    }
                    let raw_req: Vec<u8> = acc.drain(..end + content_len).collect();
                    req_log
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&raw_req).to_string());

                    let next_reply = {
                        let mut q = queue.lock().unwrap();
                        match exhaustion {
                            QueueExhaustion::RepeatLast => {
                                if q.len() > 1 {
                                    q.pop_front()
                                } else {
                                    Some(
                                        q.front()
                                            .cloned()
                                            .unwrap_or_else(|| KeepAliveReply::ok("{}")),
                                    )
                                }
                            }
                            QueueExhaustion::Close => q.pop_front(),
                        }
                    };
                    let Some(reply) = next_reply else {
                        break;
                    };

                    if !reply.delay.is_zero() {
                        std::thread::sleep(reply.delay);
                    }
                    let reason = match reply.status {
                        200 => "OK",
                        302 => "Found",
                        _ => "Error",
                    };
                    let location = reply
                        .location
                        .as_deref()
                        .map(|v| format!("location: {v}\r\n"))
                        .unwrap_or_default();
                    let raw = format!(
                        "HTTP/1.1 {} {}\r\ncontent-type: application/json\r\n{}content-length: {}\r\nconnection: keep-alive\r\n\r\n{}",
                        reply.status,
                        reason,
                        location,
                        reply.body.len(),
                        reply.body
                    );
                    if stream.write_all(raw.as_bytes()).is_err() || stream.flush().is_err() {
                        break;
                    }
                }
            });
        }
    });

    KeepAliveServer {
        base,
        connections,
        requests,
    }
}
