//! Client of the node's HTTP pages (127.0.0.1, one request per connection): the chain's
//! figures, whole blocks, the pool address's coins, and the handing in of a transfer.

use serde_json::Value;
use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum NodeError {
    /// The node could not be reached at all: nothing was asked of it.
    Connect(String),
    /// The node answered and said no (status and its words).
    Refused(u16, String),
    /// The request left, the answer did not come back whole: the outcome is unknown.
    Transport(String),
}

impl fmt::Display for NodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeError::Connect(e) => write!(f, "node unreachable: {e}"),
            NodeError::Refused(status, e) => write!(f, "refused by the node ({status}): {e}"),
            NodeError::Transport(e) => write!(f, "no complete answer from the node: {e}"),
        }
    }
}

pub struct Node {
    addr: SocketAddr,
}

impl Node {
    pub fn new(addr: SocketAddr) -> Self {
        Node { addr }
    }

    fn request(&self, head: String, body: &[u8], seconds: u64) -> Result<(u16, String), NodeError> {
        let mut stream = TcpStream::connect_timeout(&self.addr, Duration::from_secs(5)).map_err(|e| NodeError::Connect(e.to_string()))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(seconds)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body)).map_err(|e| NodeError::Transport(e.to_string()))?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|e| NodeError::Transport(e.to_string()))?;
        let text = String::from_utf8_lossy(&raw);
        let (head, payload) = text.split_once("\r\n\r\n").ok_or_else(|| NodeError::Transport("short answer".into()))?;
        let status: u16 = head.split_whitespace().nth(1).and_then(|s| s.parse().ok()).ok_or_else(|| NodeError::Transport("no status".into()))?;
        // A body sent in chunks is put back together.
        let payload = if head.to_ascii_lowercase().contains("transfer-encoding: chunked") { unchunk(payload) } else { payload.to_string() };
        Ok((status, payload))
    }

    /// A page that only reads. Anything but 200 is a refusal.
    pub fn get(&self, path: &str) -> Result<Value, NodeError> {
        let head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        let (status, payload) = self.request(head, b"", 20)?;
        if status != 200 {
            return Err(NodeError::Refused(status, words(&payload)));
        }
        serde_json::from_str(payload.trim()).map_err(|e| NodeError::Transport(format!("answer is not JSON ({e})")))
    }

    /// The text of a page, as the node wrote it (for a file another program reads).
    pub fn get_text(&self, path: &str) -> Result<String, NodeError> {
        let head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        let (status, payload) = self.request(head, b"", 20)?;
        if status != 200 {
            return Err(NodeError::Refused(status, words(&payload)));
        }
        Ok(payload)
    }

    /// Hands a signed transfer in. 201: the node holds it and gives its identifier. 4xx:
    /// refused, nothing was taken. Anything else: unknown.
    pub fn post_transaction(&self, transfer: &str) -> Result<String, NodeError> {
        let head = format!(
            "POST /transaction HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            transfer.len()
        );
        let (status, payload) = self.request(head, transfer.as_bytes(), 60)?;
        match status {
            201 => {
                let value: Value = serde_json::from_str(payload.trim()).map_err(|e| NodeError::Transport(format!("answer is not JSON ({e})")))?;
                value.get("tx_id").and_then(Value::as_str).map(str::to_string).ok_or_else(|| NodeError::Transport("accepted without an identifier".into()))
            }
            400..=499 => Err(NodeError::Refused(status, words(&payload))),
            _ => Err(NodeError::Transport(format!("status {status}: {}", words(&payload)))),
        }
    }
}

/// The node's reason, out of `{"error": "..."}` or as plain text, shortened.
fn words(payload: &str) -> String {
    let text = serde_json::from_str::<Value>(payload.trim())
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| payload.trim().to_string());
    text.chars().take(300).collect()
}

fn unchunk(payload: &str) -> String {
    let mut out = String::new();
    let mut rest = payload;
    while let Some((size, after)) = rest.split_once("\r\n") {
        let Ok(size) = usize::from_str_radix(size.trim(), 16) else { break };
        if size == 0 || after.len() < size {
            break;
        }
        out.push_str(&after[..size]);
        rest = after[size..].trim_start_matches("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunked_bodies_and_reasons() {
        assert_eq!(unchunk("5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"), "hello world");
        assert_eq!(words("{\"error\": \"coin X does not exist\"}"), "coin X does not exist");
        assert_eq!(words("404 page not found\n"), "404 page not found");
    }
}
