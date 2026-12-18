//! Lightweight loopback HTTP client/server helpers for `caddy_check`.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::timeout;

#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

pub struct CaddyClient<'a> {
    pub binding: &'a str,
}

impl CaddyClient<'_> {
    pub async fn send(
        &self,
        path: &str,
        method: &str,
        extra: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<HttpResponse, String> {
        raw_http_request(self.binding, method, path, "portal.test", extra, body).await
    }
}

pub async fn start_mock_api() -> Result<(u16, oneshot::Sender<()>), String> {
    let listener = TcpListener::bind("0.0.0.0:0")
        .await
        .map_err(|e| format!("failed to bind mock API listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("mock API local_addr failed: {e}"))?
        .port();
    let (tx, mut rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { break; };
                    tokio::spawn(handle_mock_conn(stream));
                }
            }
        }
    });
    Ok((port, tx))
}

async fn handle_mock_conn(mut stream: TcpStream) {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        match timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
            Ok(Ok(n)) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    break pos;
                }
                if buf.len() > 64 * 1024 {
                    return;
                }
            }
        }
    };

    let (method, path, content_len) = {
        let head = String::from_utf8_lossy(&buf[..header_end]);
        let mut lines = head.split("\r\n");
        let req_line = lines.next().unwrap_or("");
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_owned();
        let path = parts.next().unwrap_or("").to_owned();
        let mut content_len = 0usize;
        for line in lines {
            if let Some((k, v)) = line.split_once(':')
                && k.trim().eq_ignore_ascii_case("content-length")
            {
                content_len = v.trim().parse().unwrap_or(0);
            }
        }
        (method, path, content_len)
    };

    if path.starts_with("/functions/v1/calendar-feed?") || path.starts_with("/auth/v1/recover?") {
        drop(stream);
        return;
    }

    let body_start = header_end + 4;
    while buf.len() - body_start < content_len {
        match timeout(Duration::from_secs(5), stream.read(&mut chunk)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
            Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let body_end = (body_start + content_len).min(buf.len());
    let body = String::from_utf8_lossy(&buf[body_start..body_end]).into_owned();
    let payload = json!({ "method": method, "path": path, "body": body }).to_string();
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nCache-Control: public, max-age=3600\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
        payload.len(),
        payload
    );
    let _ = stream.write_all(resp.as_bytes()).await;
}

fn decode_chunked(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut pos = 0;
    loop {
        let Some(rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            return Err("truncated chunked response".to_owned());
        };
        let size_line = std::str::from_utf8(&raw[pos..pos + rel])
            .map_err(|_| "invalid chunk size".to_owned())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let size =
            usize::from_str_radix(size_line, 16).map_err(|_| "invalid chunk hex".to_owned())?;
        pos += rel + 2;
        if size == 0 {
            break;
        }
        if pos + size + 2 > raw.len() {
            return Err("incomplete chunk payload".to_owned());
        }
        out.extend_from_slice(&raw[pos..pos + size]);
        pos += size + 2;
    }
    Ok(out)
}

pub async fn raw_http_request(
    addr: &str,
    method: &str,
    raw_path: &str,
    host: &str,
    extra_headers: &[(&str, &str)],
    body: Option<&str>,
) -> Result<HttpResponse, String> {
    let mut stream = timeout(Duration::from_secs(5), TcpStream::connect(addr))
        .await
        .map_err(|_| format!("connect to {addr} timed out"))?
        .map_err(|e| format!("connect to {addr} failed: {e}"))?;
    let body_bytes = body.unwrap_or("").as_bytes();
    let mut req = format!(
        "{method} {raw_path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nAccept-Encoding: identity\r\n"
    );
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if body.is_some() || method == "POST" {
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    if !body_bytes.is_empty() {
        stream
            .write_all(body_bytes)
            .await
            .map_err(|e| e.to_string())?;
    }

    let mut raw = Vec::new();
    timeout(Duration::from_secs(5), stream.read_to_end(&mut raw))
        .await
        .map_err(|_| format!("read from {addr} timed out"))?
        .map_err(|e| e.to_string())?;
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "malformed HTTP response".to_owned())?;
    let head = String::from_utf8_lossy(&raw[..sep]);
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("invalid HTTP status line: {status_line}"))?;
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let body_slice = &raw[sep + 4..];
    let decoded = if headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        decode_chunked(body_slice)?
    } else {
        body_slice.to_vec()
    };
    Ok(HttpResponse {
        status,
        headers,
        body: String::from_utf8_lossy(&decoded).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[tokio::test(flavor = "current_thread")]
    async fn mock_api_echoes_json_and_drops_sensitive_paths() {
        let (port, tx) = start_mock_api().await.unwrap();
        let addr = format!("127.0.0.1:{port}");
        let resp = raw_http_request(
            &addr,
            "POST",
            "/rest/v1/rpc/check?a=1",
            "localhost",
            &[],
            Some("hello"),
        )
        .await
        .unwrap();
        assert_eq!(resp.status, 200);
        let json: Value = serde_json::from_str(&resp.body).unwrap();
        assert_eq!(
            json,
            json!({ "method": "POST", "path": "/rest/v1/rpc/check?a=1", "body": "hello" })
        );
        assert!(
            raw_http_request(
                &addr,
                "GET",
                "/functions/v1/calendar-feed?token=secret",
                "localhost",
                &[],
                None
            )
            .await
            .is_err()
        );
        let _ = tx.send(());
    }
}
