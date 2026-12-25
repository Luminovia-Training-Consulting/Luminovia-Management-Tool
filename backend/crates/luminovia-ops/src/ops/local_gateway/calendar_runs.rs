//! HTTP/PostgREST enrichment bridge for `/rest/v1/rpc/calendar_course_runs`.
//!
//! Mirrors `backend/crates/luminovia-reader/src/planner/scope.rs` (`time_zone` and confirmed
//! `lecturers`) using only the caller's JWT against PostgREST — zero SQLx.

use super::{GatewayState, error_response, json_response, proxy, secure_headers};
use axum::{
    body::Body,
    http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header},
};
use http_body_util::{BodyExt, Limited};
use hyper::body::Incoming;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

const MAX_RPC_BODY: usize = 16 * 1024;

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
        if proxy::is_hop_by_hop(name, &tokens)
            || *name == header::CONTENT_LENGTH
            || *name == header::CONTENT_ENCODING
        {
            continue;
        }
        out.append(name.clone(), value.clone());
    }
    out
}

fn raw_response(status: StatusCode, mut headers: HeaderMap, body: bytes::Bytes) -> Response<Body> {
    secure_headers(&mut headers, None);
    let mut out = Response::new(Body::from(body));
    *out.status_mut() = status;
    *out.headers_mut() = headers;
    out
}

fn attach_cors_if_missing(headers: &mut HeaderMap, state: &GatewayState, req_headers: &HeaderMap) {
    if !headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
        for (name, value) in local_cors_headers(state, req_headers) {
            if let Some(name) = name {
                headers.append(name, value);
            }
        }
    }
}

async fn send_upstream(
    state: &GatewayState,
    method: Method,
    path: &str,
    query: Option<&str>,
    req_headers: &HeaderMap,
    body_bytes: Option<Vec<u8>>,
) -> Result<(StatusCode, HeaderMap, bytes::Bytes), Response<Body>> {
    let Ok(target_url) = state.upstream_url(path, query) else {
        return Err(error_response(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            local_cors_headers(state, req_headers),
        ));
    };
    let conn_tokens = proxy::connection_header_tokens(req_headers);
    let req_method =
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::GET);
    let mut outbound = state.http.request(req_method, target_url);
    for (name, value) in req_headers {
        if proxy::is_hop_by_hop(name, &conn_tokens)
            || *name == header::CONTENT_LENGTH
            || *name == header::ACCEPT_ENCODING
            || (*name == header::ACCEPT && path != "/rest/v1/rpc/calendar_course_runs")
        {
            continue;
        }
        outbound = outbound.header(name.clone(), value.clone());
    }
    if path != "/rest/v1/rpc/calendar_course_runs" {
        outbound = outbound.header(header::ACCEPT, "application/json");
    }
    if let Some(bytes) = body_bytes {
        outbound = outbound.body(bytes);
    }
    let upstream_resp = match outbound.send().await {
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

fn enrich_rows(page: &mut Value, metadata: &HashMap<String, (String, Vec<Value>)>) {
    let Some(items) = page.get_mut("items").and_then(Value::as_array_mut) else {
        return;
    };
    for item in items {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        let id = obj
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let (tz, lecturers) = metadata
            .get(&id)
            .cloned()
            .unwrap_or_else(|| ("Europe/Berlin".to_owned(), Vec::new()));
        obj.entry("time_zone").or_insert_with(|| Value::String(tz));
        obj.entry("lecturers")
            .or_insert_with(|| Value::Array(lecturers));
    }
}

fn parse_metadata_rows(rows: &[Value]) -> HashMap<String, (String, Vec<Value>)> {
    let mut out = HashMap::new();
    for row in rows {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let tz = row
            .get("time_zone")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Europe/Berlin")
            .to_owned();
        let mut by_id: BTreeMap<String, String> = BTreeMap::new();
        if let Some(jobs) = row.get("jobs").and_then(Value::as_array) {
            for job in jobs {
                if let Some(claims) = job.get("job_claims").and_then(Value::as_array) {
                    for claim in claims {
                        if claim.get("status").and_then(Value::as_str) != Some("confirmed") {
                            continue;
                        }
                        let Some(lecturer_id) = claim.get("lecturer_id").and_then(Value::as_str)
                        else {
                            continue;
                        };
                        let name = claim
                            .get("profiles")
                            .and_then(|p| p.get("display_name"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .trim();
                        if !name.is_empty() {
                            by_id
                                .entry(lecturer_id.to_owned())
                                .or_insert_with(|| name.to_owned());
                        }
                    }
                }
            }
        }
        let mut pairs: Vec<(String, String)> = by_id.into_iter().collect();
        pairs.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let lecturers = pairs
            .into_iter()
            .map(|(lid, display_name)| json!({ "id": lid, "display_name": display_name }))
            .collect();
        out.insert(id.to_owned(), (tz, lecturers));
    }
    out
}

fn strip_include_events(bytes: Vec<u8>) -> Vec<u8> {
    let Ok(mut payload) = serde_json::from_slice::<Value>(&bytes) else {
        return bytes;
    };
    let Some(obj) = payload.as_object_mut() else {
        return bytes;
    };
    if obj.remove("p_include_events").is_none() {
        return bytes;
    }
    serde_json::to_vec(&payload).unwrap_or(bytes)
}

pub async fn handle(state: Arc<GatewayState>, request: Request<Incoming>) -> Response<Body> {
    let method = request.method().clone();
    if method != Method::POST && method != Method::GET {
        return proxy::handle(state, request).await;
    }
    let query = request.uri().query().map(str::to_owned);
    let req_headers = request.headers().clone();
    let body_bytes = if method == Method::POST {
        match Limited::new(request.into_body(), MAX_RPC_BODY)
            .collect()
            .await
        {
            Ok(collected) => Some(strip_include_events(collected.to_bytes().to_vec())),
            Err(_) => {
                return error_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "invalid_request",
                    local_cors_headers(&state, &req_headers),
                );
            }
        }
    } else {
        None
    };

    let (status, mut resp_headers, resp_bytes) = match send_upstream(
        &state,
        method,
        "/rest/v1/rpc/calendar_course_runs",
        query.as_deref(),
        &req_headers,
        body_bytes,
    )
    .await
    {
        Ok(res) => res,
        Err(resp) => return resp,
    };
    attach_cors_if_missing(&mut resp_headers, &state, &req_headers);
    if !status.is_success() {
        return raw_response(status, resp_headers, resp_bytes);
    }
    let Ok(mut page) = serde_json::from_slice::<Value>(&resp_bytes) else {
        return raw_response(status, resp_headers, resp_bytes);
    };

    let mut seen = HashSet::new();
    let ids: Vec<String> = page
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("id").and_then(Value::as_str))
                .filter(|id| !id.is_empty() && seen.insert((*id).to_owned()))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut metadata = HashMap::new();
    if !ids.is_empty() {
        let mut meta_headers = HeaderMap::new();
        for key in [
            header::AUTHORIZATION,
            header::HeaderName::from_static("apikey"),
        ] {
            if let Some(val) = req_headers.get(&key) {
                meta_headers.insert(key, val.clone());
            }
        }
        let id_list = ids.join(",");
        let full_query = format!(
            "id=in.({id_list})&select=id,time_zone,jobs(job_claims(status,lecturer_id,profiles!job_claims_lecturer_id_fkey(display_name)))"
        );
        let fetched = send_upstream(
            &state,
            Method::GET,
            "/rest/v1/course_runs",
            Some(&full_query),
            &meta_headers,
            None,
        )
        .await;
        match fetched {
            Ok((s, _, bytes)) if s.is_success() => {
                if let Ok(Value::Array(rows)) = serde_json::from_slice::<Value>(&bytes) {
                    metadata = parse_metadata_rows(&rows);
                }
            }
            Ok((s, _, _)) if s.is_client_error() => {
                let fallback_query = format!("id=in.({id_list})&select=id,time_zone");
                if let Ok((fs, _, fbytes)) = send_upstream(
                    &state,
                    Method::GET,
                    "/rest/v1/course_runs",
                    Some(&fallback_query),
                    &meta_headers,
                    None,
                )
                .await
                    && fs.is_success()
                    && let Ok(Value::Array(rows)) = serde_json::from_slice::<Value>(&fbytes)
                {
                    metadata = parse_metadata_rows(&rows);
                }
            }
            _ => {}
        }
    }

    enrich_rows(&mut page, &metadata);
    json_response(status, &page, resp_headers)
}
