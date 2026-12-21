//! One plain-HTTP `GET` of a JSON document, on an address given by install.sh: the local
//! Miningcore API, or the statistics of a pool that runs beside it. A full HTTP client would
//! pull in far more code than these few local requests justify.

use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// The largest answer read: the list of pools is a few kilobytes, 100 blocks under 100.
const MAX_ANSWER: u64 = 2 * 1024 * 1024;

/// "http://127.0.0.1:4000/api/pools" -> ("127.0.0.1:4000", "/api/pools").
pub fn split_url(url: &str) -> Result<(String, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("{url}: only http:// addresses are read"))?;
    let (authority, path) = match rest.find('/') {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or_else(|| format!("{url}: a port is needed"))?;
    let host_ok = !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    let path_ok = path
        .bytes()
        .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\');
    if !host_ok || port.parse::<u16>().is_err() || !path_ok {
        return Err(format!("{url}: not an address this service reads"));
    }
    Ok((authority.to_string(), path.to_string()))
}

/// Status and body of a raw HTTP/1.1 answer; a chunked body is put back together.
pub fn parse_answer(raw: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("answer without headers")?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("answer without a status")?;
    let chunked = lines.any(|l| {
        l.split_once(':').is_some_and(|(name, value)| {
            name.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
        })
    });
    let mut body = &raw[split + 4..];
    if !chunked {
        return Ok((status, body.to_vec()));
    }
    let mut decoded = Vec::with_capacity(body.len());
    loop {
        let end = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("truncated chunk size")?;
        let size_text = String::from_utf8_lossy(&body[..end]);
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "unreadable chunk size")?;
        body = &body[end + 2..];
        if size == 0 {
            return Ok((status, decoded));
        }
        if body.len() < size + 2 {
            return Err("truncated chunk".into());
        }
        decoded.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
}

/// The JSON document at `url`. `host` replaces the `Host` header when the program asked
/// only answers to one name (ltr-pool refuses anything but "localhost").
pub async fn get_json(url: &str, host: Option<&str>) -> Result<Value, String> {
    let (authority, path) = split_url(url)?;
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(authority.as_str())
            .await
            .map_err(|e| format!("{url}: {e}"))?;
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
            host.unwrap_or(&authority)
        );
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|e| format!("{url}: {e}"))?;
        let mut raw = Vec::new();
        stream
            .take(MAX_ANSWER)
            .read_to_end(&mut raw)
            .await
            .map_err(|e| format!("{url}: {e}"))?;
        Ok::<Vec<u8>, String>(raw)
    };
    let raw = tokio::time::timeout(Duration::from_secs(5), exchange)
        .await
        .map_err(|_| format!("{url}: no answer in 5 s"))??;
    let (status, body) = parse_answer(&raw).map_err(|e| format!("{url}: {e}"))?;
    if status != 200 {
        return Err(format!("{url}: status {status}"));
    }
    serde_json::from_slice(&body).map_err(|e| format!("{url}: unreadable answer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_split_into_where_to_connect_and_what_to_ask() {
        assert_eq!(
            split_url("http://127.0.0.1:4000/api/pools").unwrap(),
            ("127.0.0.1:4000".to_string(), "/api/pools".to_string())
        );
        assert_eq!(
            split_url("http://10.0.0.5:8656").unwrap(),
            ("10.0.0.5:8656".to_string(), "/".to_string())
        );
        for bad in [
            "https://127.0.0.1:4000/x",
            "http://127.0.0.1/x",
            "http://127.0.0.1:port/x",
            "http://a b:80/x",
            "http://127.0.0.1:80/a b",
            "http://127.0.0.1:80/a\r\nX: y",
        ] {
            assert!(split_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_plain_and_a_chunked_answer_are_read() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}";
        assert_eq!(parse_answer(plain).unwrap(), (200, b"{}".to_vec()));
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\n{\"a\r\n4;x=1\r\n\":1}\r\n0\r\n\r\n";
        assert_eq!(parse_answer(chunked).unwrap(), (200, b"{\"a\":1}".to_vec()));
        let refused = b"HTTP/1.1 421 Misdirected Request\r\n\r\n";
        assert_eq!(parse_answer(refused).unwrap().0, 421);
        assert!(parse_answer(b"garbage").is_err());
        assert!(
            parse_answer(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab").is_err()
        );
    }
}
