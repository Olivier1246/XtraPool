//! Client of the node's JSON-RPC (HTTP on 127.0.0.1, one request per connection).

use serde_json::{json, Value};
use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum RpcError {
    /// The node could not be reached at all: nothing was asked of it.
    Connect(String),
    /// The node answered with an error: the request was understood and refused.
    Refused(String),
    /// The cookie or password is not the node's (the node restarted, most often).
    Auth,
    /// The request left, the answer did not come back whole: the outcome is unknown.
    Transport(String),
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RpcError::Connect(e) => write!(f, "node unreachable: {e}"),
            RpcError::Refused(e) => write!(f, "refused by the node: {e}"),
            RpcError::Auth => write!(f, "RPC login refused by the node"),
            RpcError::Transport(e) => write!(f, "no complete answer from the node: {e}"),
        }
    }
}

pub struct Node {
    addr: SocketAddr,
    auth: String,
}

impl Node {
    /// `login` is "user:password" (for the cookie: "__cookie__:<content of rpc.cookie>").
    pub fn new(addr: SocketAddr, login: &str) -> Self {
        Node { addr, auth: base64(login.as_bytes()) }
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.call_timeout(method, params, 60)
    }

    pub fn call_timeout(&self, method: &str, params: Value, seconds: u64) -> Result<Value, RpcError> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let mut stream = TcpStream::connect_timeout(&self.addr, Duration::from_secs(5))
            .map_err(|e| RpcError::Connect(e.to_string()))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(seconds)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
        let request = format!(
            "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nAuthorization: Basic {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            self.auth,
            body.len(),
            body
        );
        stream.write_all(request.as_bytes()).map_err(|e| RpcError::Transport(e.to_string()))?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|e| RpcError::Transport(e.to_string()))?;
        let text = String::from_utf8_lossy(&raw);
        let (head, payload) = text.split_once("\r\n\r\n").ok_or_else(|| RpcError::Transport("short answer".into()))?;
        let status = head.split_whitespace().nth(1).unwrap_or("");
        if status == "401" {
            return Err(RpcError::Auth);
        }
        let value: Value = serde_json::from_str(payload).map_err(|e| RpcError::Transport(format!("answer is not JSON ({e})")))?;
        if let Some(err) = value.get("error").filter(|e| !e.is_null()) {
            let message = err.get("message").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| err.to_string());
            return Err(RpcError::Refused(message));
        }
        if status != "200" {
            return Err(RpcError::Transport(format!("HTTP status {status}")));
        }
        Ok(value.get("result").cloned().unwrap_or(Value::Null))
    }
}

fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { TABLE[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_known_values() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(super::base64(b"canary:secret"), "Y2FuYXJ5OnNlY3JldA==");
    }
}
