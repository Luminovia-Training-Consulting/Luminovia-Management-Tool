//! HTTP/PostgREST bridge for resource comment ratings on the local gateway.
//!
//! Mirrors `backend/src/invoice_repository/comments/discussion/rating.rs` without
//! touching SQLx so `data_access_inventory` stays strictly HTTP-only.

use super::{GatewayState, error_response, json_response, proxy, secure_headers};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Arc;

const MAX_COMMENT_RPC_BODY: usize = 64 * 1024;
const MAX_SUMMARY_ROWS: usize = 50_000;
const SUMMARY_PAGE_LIMIT: usize = 100;
const HEADERS: [&str; 5] = [
    "[★☆☆☆☆]\n",
    "[★★☆☆☆]\n",
    "[★★★☆☆]\n",
    "[★★★★☆]\n",
    "[★★★★★]\n",
];

pub fn split(body: &str) -> (Option<u8>, &str) {
    for (i, prefix) in HEADERS.iter().enumerate() {
        if let Some(text) = body.strip_prefix(prefix) {
            return (Some(i as u8 + 1), text);
        }
    }
    (None, body)
}

fn body_valid(value: &str) -> bool {
    (1..=5000).contains(&value.trim_matches(' ').chars().count())
        && !value
            .chars()
            .any(|c| matches!(c, '\u{0}'..='\u{8}' | '\u{b}' | '\u{c}' | '\u{e}'..='\u{1f}'))
}

pub fn encode(text: Option<&str>, score: Option<u8>) -> Result<String, &'static str> {
    let text = text.ok_or("invalid_request")?;
    // Zero explicitly clears an existing rating. Plain posts stay unchanged.
    let prefix = match score.unwrap_or_default() {
        0 => "",
        s @ 1..=5 => HEADERS[s as usize - 1],
        _ => return Err("invalid_request"),
    };
    if !text.trim().is_empty() && prefix.is_empty() && split(text).0.is_some() && score.is_some() {
        return Err("invalid_request");
    }
    if text.trim().is_empty() && prefix.is_empty() {
        return Err("invalid_request");
    }
    let stored = format!("{prefix}{text}");
    if stored.chars().count() > 5000 || !body_valid(&stored) {
        return Err("invalid_request");
    }
    Ok(stored)
}

pub fn summary(rows: Vec<(String, String)>) -> Result<Value, &'static str> {
    if rows.len() > MAX_SUMMARY_ROWS {
        return Err("invalid_request");
    }
    let mut seen = HashSet::new();
    let mut points = 0u32;
    for (author, body) in rows {
        if let (Some(stars), _) = split(&body)
            && seen.insert(author)
        {
            points += u32::from(stars);
        }
    }
    Ok(json!({ "count": seen.len(), "points": points }))
}

fn local_cors_headers(state: &GatewayState, req_headers: &HeaderMap) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(Some(origin)) = state.check_origin(req_headers, false)
        && let Ok(val) = HeaderValue::from_str(&origin)
    {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    headers
}

fn copy_response_headers(src: &HeaderMap) -> HeaderMap {
    let tokens = proxy::connection_header_tokens(src);
    let mut out = HeaderMap::new();
    for (name, value) in src {
        if proxy::is_hop_by_hop(name, &tokens) || *name == header::CONTENT_LENGTH {
            continue;
        }
        out.append(name.clone(), value.clone());
    }
    out
}

async fn forward_post(
    state: &GatewayState,
    path: &str,
    query: Option<&str>,
    req_headers: &HeaderMap,
    body_bytes: Vec<u8>,
) -> Result<(StatusCode, HeaderMap, bytes::Bytes), Response<Body>> {
    let Ok(target_url) = state.upstream_url(path, query) else {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            local_cors_headers(state, req_headers),
        ));
    };
    let conn_tokens = proxy::connection_header_tokens(req_headers);
    let mut outbound = state.http.post(target_url);
    for (name, value) in req_headers {
        if proxy::is_hop_by_hop(name, &conn_tokens) || *name == header::CONTENT_LENGTH {
            continue;
        }
        outbound = outbound.header(name.clone(), value.clone());
    }
    let upstream_resp = match outbound.body(body_bytes).send().await {
        Ok(r) => r,
        Err(_) => {
            return Err(error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                local_cors_headers(state, req_headers),
            ));
        }
    };
    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let resp_headers = copy_response_headers(upstream_resp.headers());
    let resp_bytes = match upstream_resp.bytes().await {
        Ok(b) => b,
        Err(_) => {
            return Err(error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                local_cors_headers(state, req_headers),
            ));
        }
    };
    Ok((status, resp_headers, resp_bytes))
}

fn parse_rating_field(map: &Map<String, Value>) -> Result<Option<u8>, ()> {
    let Some(val) = map.get("p_rating") else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    let num = val.as_u64().ok_or(())?;
    u8::try_from(num).map(Some).map_err(|_| ())
}

fn raw_response(status: StatusCode, headers: HeaderMap, body: bytes::Bytes) -> Response<Body> {
    let mut out = Response::new(Body::from(body));
    *out.status_mut() = status;
    *out.headers_mut() = headers;
    out
}

pub async fn handle_write(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let req_headers = request.headers().clone();
    let Ok(collected) = Limited::new(request.into_body(), MAX_COMMENT_RPC_BODY)
        .collect()
        .await
    else {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_too_large",
            local_cors_headers(&state, &req_headers),
        );
    };
    let raw_bytes = collected.to_bytes();
    let outgoing = if let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&raw_bytes)
        && map.contains_key("p_rating")
    {
        let Ok(score) = parse_rating_field(&map) else {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                local_cors_headers(&state, &req_headers),
            );
        };
        map.remove("p_rating");
        if let Some(rating) = score {
            let text = map.get("p_body").and_then(Value::as_str);
            let Ok(encoded) = encode(text, Some(rating)) else {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    local_cors_headers(&state, &req_headers),
                );
            };
            map.insert("p_body".to_owned(), Value::String(encoded));
        }
        serde_json::to_vec(&Value::Object(map)).unwrap_or_else(|_| raw_bytes.to_vec())
    } else {
        raw_bytes.to_vec()
    };

    match forward_post(&state, &path, query.as_deref(), &req_headers, outgoing).await {
        Ok((status, headers, bytes)) => raw_response(status, headers, bytes),
        Err(resp) => resp,
    }
}

pub async fn handle_list(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let path = request.uri().path().to_owned();
    let query = request.uri().query().map(str::to_owned);
    let req_headers = request.headers().clone();
    let Ok(collected) = Limited::new(request.into_body(), MAX_COMMENT_RPC_BODY)
        .collect()
        .await
    else {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request_too_large",
            local_cors_headers(&state, &req_headers),
        );
    };
    let raw_bytes = collected.to_bytes();
    let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(&raw_bytes) else {
        return match forward_post(
            &state,
            &path,
            query.as_deref(),
            &req_headers,
            raw_bytes.to_vec(),
        )
        .await
        {
            Ok((status, headers, bytes)) => raw_response(status, headers, bytes),
            Err(resp) => resp,
        };
    };

    let want_summary = match map.remove("p_summary") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                local_cors_headers(&state, &req_headers),
            );
        }
    };

    if want_summary {
        return handle_summary(&state, &path, &req_headers, map).await;
    }

    let outgoing = serde_json::to_vec(&Value::Object(map)).unwrap_or_else(|_| raw_bytes.to_vec());
    let (status, mut headers, resp_bytes) =
        match forward_post(&state, &path, query.as_deref(), &req_headers, outgoing).await {
            Ok(res) => res,
            Err(resp) => return resp,
        };
    if status.is_success()
        && let Ok(Value::Array(mut rows)) = serde_json::from_slice::<Value>(&resp_bytes)
    {
        for item in &mut rows {
            if let Value::Object(obj) = item
                && let Some(raw_body) = obj.get("body").and_then(Value::as_str)
            {
                let (rating, stripped) = split(raw_body);
                let stripped_owned = stripped.to_owned();
                obj.insert("body".to_owned(), Value::String(stripped_owned));
                obj.insert(
                    "rating".to_owned(),
                    rating.map_or(Value::Null, |r| json!(r)),
                );
            }
        }
        if let Ok(rewritten) = serde_json::to_vec(&Value::Array(rows)) {
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json; charset=utf-8"),
            );
            return raw_response(status, headers, rewritten.into());
        }
    }
    raw_response(status, headers, resp_bytes)
}

async fn handle_summary(
    state: &GatewayState,
    path: &str,
    req_headers: &HeaderMap,
    map: Map<String, Value>,
) -> Response<Body> {
    let has_cursor = map.get("p_before_at").is_some_and(|v| !v.is_null())
        || map.get("p_before_id").is_some_and(|v| !v.is_null());
    if has_cursor {
        return error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            local_cors_headers(state, req_headers),
        );
    }
    let kind = map.get("p_kind").cloned().unwrap_or(Value::Null);
    let id = map.get("p_id").cloned().unwrap_or(Value::Null);
    let mut before_at: Option<String> = None;
    let mut before_id: Option<String> = None;
    let mut visible_rows: Vec<(String, String)> = Vec::new();
    let mut scanned = 0usize;

    let mut cors_headers = loop {
        let mut page_req = Map::new();
        page_req.insert("p_kind".to_owned(), kind.clone());
        page_req.insert("p_id".to_owned(), id.clone());
        page_req.insert("p_limit".to_owned(), json!(SUMMARY_PAGE_LIMIT));
        if let (Some(at), Some(cursor_id)) = (&before_at, &before_id) {
            page_req.insert("p_before_at".to_owned(), Value::String(at.clone()));
            page_req.insert("p_before_id".to_owned(), Value::String(cursor_id.clone()));
        }
        let body = serde_json::to_vec(&Value::Object(page_req)).unwrap_or_default();
        let (status, resp_headers, resp_bytes) =
            match forward_post(state, path, None, req_headers, body).await {
                Ok(res) => res,
                Err(resp) => return resp,
            };
        if !status.is_success() {
            return raw_response(status, resp_headers, resp_bytes);
        }
        let Ok(Value::Array(rows)) = serde_json::from_slice::<Value>(&resp_bytes) else {
            return error_response(
                StatusCode::BAD_GATEWAY,
                "upstream_unavailable",
                local_cors_headers(state, req_headers),
            );
        };
        let page_len = rows.len();
        scanned = scanned.saturating_add(page_len);
        if scanned > MAX_SUMMARY_ROWS {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                local_cors_headers(state, req_headers),
            );
        }
        for row in &rows {
            let hidden = row.get("hidden").and_then(Value::as_bool).unwrap_or(false);
            let withdrawn = row
                .get("withdrawn")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if !hidden
                && !withdrawn
                && let (Some(author), Some(body)) = (
                    row.get("author_id").and_then(Value::as_str),
                    row.get("body").and_then(Value::as_str),
                )
            {
                visible_rows.push((author.to_owned(), body.to_owned()));
            }
        }
        if page_len < SUMMARY_PAGE_LIMIT {
            break resp_headers;
        }
        let Some(last) = rows.last() else {
            break resp_headers;
        };
        let (Some(next_at), Some(next_id)) = (
            last.get("created_at").and_then(Value::as_str),
            last.get("id").and_then(Value::as_str),
        ) else {
            break resp_headers;
        };
        if before_at.as_deref() == Some(next_at) && before_id.as_deref() == Some(next_id) {
            break resp_headers;
        }
        before_at = Some(next_at.to_owned());
        before_id = Some(next_id.to_owned());
    };

    match summary(visible_rows) {
        Ok(value) => {
            secure_headers(&mut cors_headers, None);
            json_response(StatusCode::OK, &value, cors_headers)
        }
        Err(code) => error_response(
            StatusCode::BAD_REQUEST,
            code,
            local_cors_headers(state, req_headers),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_round_trip_matches_invoice_repository() {
        let original = "Zeit knapp, mehr Praxis nötig.";
        for stars in 1..=5 {
            let stored = encode(Some(original), Some(stars)).unwrap();
            assert_eq!(split(&stored), (Some(stars), original));
        }
        assert_eq!(
            split(&encode(Some(original), None).unwrap()),
            (None, original)
        );
        assert_eq!(encode(Some(""), Some(4)).unwrap(), HEADERS[3]);
        assert!(encode(Some("   "), None).is_err());
        assert!(encode(Some(original), Some(6)).is_err());
        assert!(encode(Some(original), Some(0)).unwrap() == original);
        assert!(encode(Some(&format!("{}fake", HEADERS[0])), Some(0)).is_err());
        assert!(encode(Some(&"a".repeat(4993)), Some(1)).is_err());
        assert!(encode(Some(&"a".repeat(4992)), Some(1)).is_ok());
    }

    #[test]
    fn summary_keeps_latest_score_per_author() {
        let rows = vec![
            ("a".to_owned(), "plain newer note".to_owned()),
            ("a".to_owned(), HEADERS[3].to_owned()),
            ("b".to_owned(), HEADERS[1].to_owned()),
            ("a".to_owned(), HEADERS[0].to_owned()),
        ];
        assert_eq!(summary(rows).unwrap(), json!({ "count": 2, "points": 6 }));
        assert_eq!(summary(vec![]).unwrap(), json!({ "count": 0, "points": 0 }));
    }
}
