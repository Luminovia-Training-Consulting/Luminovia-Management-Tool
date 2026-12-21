//! Full HTTP reverse proxy and WebSocket bidirectional TCP tunnel to the
//! loopback upstream Supabase Kong gateway.

use super::{GatewayState, error_response};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderName, HeaderValue, Request, Response, StatusCode, header},
};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const HOP_BY_HOP: &[&str] = &[
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
    "host",
];

pub(super) fn is_hop_by_hop(name: &HeaderName, connection_tokens: &[String]) -> bool {
    let lower = name.as_str().to_ascii_lowercase();
    HOP_BY_HOP.contains(&lower.as_str()) || connection_tokens.iter().any(|t| t == &lower)
}

pub(super) fn connection_header_tokens(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect()
}

fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    let has_upgrade = headers
        .get_all(header::UPGRADE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| v.eq_ignore_ascii_case("websocket"));
    let has_conn = connection_header_tokens(headers)
        .iter()
        .any(|t| t == "upgrade");
    has_upgrade && has_conn
}

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    if is_websocket_upgrade(request.headers()) {
        return handle_websocket(state, request).await;
    }

    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let req_headers = request.headers().clone();

    let Ok(target_url) = state.upstream_url(&path, query.as_deref()) else {
        return error_response(StatusCode::BAD_REQUEST, "invalid_request", HeaderMap::new());
    };
    let req_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => m,
        Err(_) => {
            return error_response(
                StatusCode::METHOD_NOT_ALLOWED,
                "method_not_allowed",
                HeaderMap::new(),
            );
        }
    };

    let body_bytes = match request.into_body().collect().await {
        Ok(c) => c.to_bytes(),
        Err(_) => {
            return error_response(StatusCode::BAD_REQUEST, "invalid_body", HeaderMap::new());
        }
    };

    let conn_tokens = connection_header_tokens(&req_headers);
    let mut outbound = state.http.request(req_method, target_url);
    for (name, value) in &req_headers {
        if is_hop_by_hop(name, &conn_tokens) {
            continue;
        }
        outbound = outbound.header(name.clone(), value.clone());
    }
    if !body_bytes.is_empty() {
        outbound = outbound.body(body_bytes);
    }

    let upstream_resp = match outbound.send().await {
        Ok(r) => r,
        Err(_) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                HeaderMap::new(),
            );
        }
    };

    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_headers = upstream_resp.headers().clone();
    let resp_conn_tokens = connection_header_tokens(&resp_headers);
    let resp_bytes = match upstream_resp.bytes().await {
        Ok(b) => b,
        Err(_) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                HeaderMap::new(),
            );
        }
    };

    let mut out = Response::new(Body::from(resp_bytes));
    *out.status_mut() = status;
    for (name, value) in &resp_headers {
        if is_hop_by_hop(name, &resp_conn_tokens) || *name == header::CONTENT_LENGTH {
            continue;
        }
        out.headers_mut().append(name.clone(), value.clone());
    }
    out
}

async fn handle_websocket(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    if state.upstream.scheme() != "http" {
        return error_response(
            StatusCode::BAD_GATEWAY,
            "websocket_upstream_unsupported",
            HeaderMap::new(),
        );
    }
    let Some(host) = state.upstream.host_str() else {
        return error_response(
            StatusCode::BAD_GATEWAY,
            "upstream_unavailable",
            HeaderMap::new(),
        );
    };
    let port = state.upstream.port_or_known_default().unwrap_or(80);
    let connect_host = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.to_owned()
    };

    let mut upstream = match tokio::time::timeout(
        std::time::Duration::from_secs(5),
        TcpStream::connect((host.trim_matches(['[', ']']), port)),
    )
    .await
    {
        Ok(Ok(s)) => s,
        Ok(Err(_)) | Err(_) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                HeaderMap::new(),
            );
        }
    };

    let path_and_query = request
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let mut handshake = format!(
        "{} {path_and_query} HTTP/1.1\r\nHost: {connect_host}:{port}\r\n",
        request.method()
    );
    for (name, value) in request.headers() {
        if *name == header::HOST {
            continue;
        }
        if let Ok(val_str) = value.to_str() {
            handshake.push_str(&format!("{name}: {val_str}\r\n"));
        }
    }
    handshake.push_str("\r\n");

    if !matches!(
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            upstream.write_all(handshake.as_bytes()),
        )
        .await,
        Ok(Ok(()))
    ) {
        return error_response(
            StatusCode::BAD_GATEWAY,
            "upstream_unavailable",
            HeaderMap::new(),
        );
    }

    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = match tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            match upstream.read(&mut chunk).await {
                Ok(0) | Err(_) => return Err(()),
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        return Ok(pos);
                    }
                    if buf.len() > 64 * 1024 {
                        return Err(());
                    }
                }
            }
        }
    })
    .await
    {
        Ok(Ok(pos)) => pos,
        Ok(Err(())) | Err(_) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                HeaderMap::new(),
            );
        }
    };

    let header_bytes = &buf[..header_end];
    let leftover = buf[header_end + 4..].to_vec();
    let header_text = match std::str::from_utf8(header_bytes) {
        Ok(s) => s,
        Err(_) => {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                HeaderMap::new(),
            );
        }
    };
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .and_then(|n| StatusCode::from_u16(n).ok())
        .unwrap_or(StatusCode::BAD_GATEWAY);

    let mut resp_headers = HeaderMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && let (Ok(name), Ok(val)) = (
                HeaderName::from_bytes(k.trim().as_bytes()),
                HeaderValue::from_str(v.trim()),
            )
        {
            resp_headers.append(name, val);
        }
    }

    if status_code != StatusCode::SWITCHING_PROTOCOLS {
        let mut resp = Response::new(Body::from(leftover));
        *resp.status_mut() = status_code;
        *resp.headers_mut() = resp_headers;
        return resp;
    }

    let on_upgrade = hyper::upgrade::on(request);
    tokio::spawn(async move {
        if let Ok(upgraded) = on_upgrade.await {
            let mut client_io = TokioIo::new(upgraded);
            if !leftover.is_empty() && client_io.write_all(&leftover).await.is_err() {
                return;
            }
            let _ = tokio::io::copy_bidirectional(&mut client_io, &mut upstream).await;
        }
    });

    let mut resp = Response::new(Body::empty());
    *resp.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    *resp.headers_mut() = resp_headers;
    resp
}
