//! The little this service asks the Lataris node: JSON-RPC over plain HTTP, read-only
//! methods (the "mining" or "read" role is enough).

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub struct Node {
    pub host: String,
    pub port: u16,
    /// "user:password", as in the file ltr-pool reads.
    pub credentials: String,
}

pub fn base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let n = u32::from(chunk[0]) << 16
            | u32::from(*chunk.get(1).unwrap_or(&0)) << 8
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(n >> 18) as usize & 63] as char);
        out.push(TABLE[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// "http://192.168.0.42:47332/" -> ("192.168.0.42", 47332). Only plain HTTP: it is what the node speaks.
pub fn parse_url(url: &str) -> Result<(String, u16), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or("the node address must begin with http://")?;
    let authority = rest.split('/').next().unwrap_or("");
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or("the node address needs a port")?;
    let port = port.parse().map_err(|_| "the node port is not a number")?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err("the node host is not a name or an IPv4 address".into());
    }
    Ok((host.to_string(), port))
}

impl Node {
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        let work = async {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
                .to_string();
            let request = format!(
                "POST / HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Basic {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                self.host,
                self.port,
                base64(self.credentials.as_bytes()),
                body.len(),
                body
            );
            let mut stream = tokio::net::TcpStream::connect((self.host.as_str(), self.port))
                .await
                .map_err(|e| format!("cannot reach the node: {e}"))?;
            stream
                .write_all(request.as_bytes())
                .await
                .map_err(|e| e.to_string())?;
            let mut answer = Vec::new();
            stream
                .take(4 << 20)
                .read_to_end(&mut answer)
                .await
                .map_err(|e| e.to_string())?;
            let text = String::from_utf8_lossy(&answer);
            let (head, body) = text
                .split_once("\r\n\r\n")
                .ok_or("the node sent no HTTP answer")?;
            let status = head.split_whitespace().nth(1).unwrap_or("");
            if status == "401" || status == "403" {
                return Err("the node refuses the credentials".to_string());
            }
            let value: Value = serde_json::from_str(body.trim())
                .map_err(|_| format!("the node answered {status} without JSON"))?;
            if let Some(error) = value.get("error").filter(|e| !e.is_null()) {
                return Err(format!(
                    "{method}: {}",
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("error")
                ));
            }
            value
                .get("result")
                .cloned()
                .ok_or_else(|| format!("{method}: no result"))
        };
        tokio::time::timeout(std::time::Duration::from_secs(10), work)
            .await
            .map_err(|_| format!("{method}: no answer from the node in 10 s"))?
    }

    pub async fn tip(&self) -> Result<u64, String> {
        self.call("getblockcount", json!([]))
            .await?
            .as_u64()
            .ok_or_else(|| "getblockcount: not a number".to_string())
    }

    pub async fn hash_at(&self, height: u64) -> Result<String, String> {
        Ok(self
            .call("getblockhash", json!([height]))
            .await?
            .as_str()
            .unwrap_or("")
            .to_ascii_lowercase())
    }

    /// (chainwork as 64 hexadecimal digits, time) of the block at a height.
    pub async fn header_at(&self, height: u64) -> Result<(String, u64), String> {
        let hash = self.hash_at(height).await?;
        let header = self.call("getblockheader", json!([hash])).await?;
        let work = header
            .get("chainwork")
            .and_then(Value::as_str)
            .ok_or("getblockheader: no chainwork")?;
        let time = header
            .get("time")
            .and_then(Value::as_u64)
            .ok_or("getblockheader: no time")?;
        Ok((work.to_string(), time))
    }
}

/// Difference of two cumulative works given as hexadecimal numbers, as a float.
pub fn work_between(older: &str, newer: &str) -> Option<f64> {
    fn halves(hex: &str) -> Option<(u128, u128)> {
        if hex.is_empty() || hex.len() > 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let padded = format!("{hex:0>64}");
        Some((
            u128::from_str_radix(&padded[..32], 16).ok()?,
            u128::from_str_radix(&padded[32..], 16).ok()?,
        ))
    }
    let (old_high, old_low) = halves(older)?;
    let (new_high, new_low) = halves(newer)?;
    if new_high == old_high {
        return new_low.checked_sub(old_low).map(|d| d as f64);
    }
    let value = |high: u128, low: u128| high as f64 * 2f64.powi(128) + low as f64;
    let difference = value(new_high, new_low) - value(old_high, old_low);
    (difference >= 0.0).then_some(difference)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("xtrapool:pa:ss", "eHRyYXBvb2w6cGE6c3M="),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn node_address() {
        assert_eq!(
            parse_url("http://192.168.0.42:47332/"),
            Ok(("192.168.0.42".into(), 47332))
        );
        assert_eq!(
            parse_url("http://node.lan:47532"),
            Ok(("node.lan".into(), 47532))
        );
        for bad in [
            "https://a:1/",
            "http://a/",
            "http://:1/",
            "http://a b:1/",
            "192.168.0.42:47332",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn work_difference() {
        let zeros = "0".repeat(61);
        assert_eq!(
            work_between(&format!("{zeros}1e0"), &format!("{zeros}25a")),
            Some(122.0)
        );
        assert_eq!(work_between("25a", "25a"), Some(0.0));
        assert_eq!(work_between("25a", "1e0"), None);
        assert_eq!(work_between("xyz", "25a"), None);
        let big = work_between(
            &format!("{}{}", "0".repeat(31), "1".to_string() + &"0".repeat(32)),
            &format!("{}{}", "0".repeat(31), "2".to_string() + &"0".repeat(32)),
        )
        .unwrap();
        assert_eq!(big, 2f64.powi(128));
    }
}
