use super::{dispatch::Worker, lti_http::uuid};
use axum::{body::Body, http::StatusCode};
use axum::{
    http::{HeaderValue, header},
    response::Response,
};
use http_body_util::{BodyExt, Limited};
use hyper::{Request, body::Incoming};
use serde_json::{Value, json};

const LINE: &str = "application/vnd.ims.lis.v2.lineitem+json";
const LIST: &str = "application/vnd.ims.lis.v2.lineitemcontainer+json";
const RESULT: &str = "application/vnd.ims.lis.v2.resultcontainer+json";
const SCORE: &str = "application/vnd.ims.lis.v1.score+json";
fn reply(
    status: u16,
    body: Value,
    content_type: Option<&str>,
    extra: &[(&str, String)],
) -> Response {
    let mut response = super::lti_http::json(status, body);
    let headers = response.headers_mut();
    if let Some(value) = content_type.and_then(|v| HeaderValue::from_str(v).ok()) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    for (name, value) in extra {
        if let (Ok(name), Ok(value)) = (
            header::HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(value),
        ) {
            headers.insert(name, value);
        }
    }
    response
}

fn error(status: u16, code: &str) -> Response {
    let mut response = reply(status, json!({"error":code}), Some("application/json"), &[]);
    if status == 401 {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response
}

pub(super) async fn handle(worker: &Worker, base: &str, request: Request<Incoming>) -> Response {
    let path = request.uri().path();
    let Some(relative) = path.strip_prefix("/functions/v1/learning-lti/ags/") else {
        return error(404, "not_found");
    };
    let parts: Vec<_> = relative.split('/').collect();
    if parts.len() < 2 || parts[1] != "lineitems" || !uuid(parts[0]) {
        return error(404, "not_found");
    }
    let deployment = parts[0].to_ascii_lowercase();
    let (item, suffix) = match parts.as_slice() {
        [_, _] => (None, None),
        [_, _, item] if uuid(item) => (Some(item.to_ascii_lowercase()), None),
        [_, _, item, suffix] if uuid(item) && matches!(*suffix, "scores" | "results") => {
            (Some(item.to_ascii_lowercase()), Some(*suffix))
        }
        _ => return error(404, "not_found"),
    };
    let method = request.method().as_str();
    let action = match (suffix, item.is_some(), method) {
        (Some("scores"), _, "POST") => Some("score"),
        (Some("results"), _, "GET") => Some("results"),
        (Some("scores"), _, _) => None,
        (Some("results"), _, _) => None,
        (None, true, "GET") => Some("read"),
        (None, true, "PUT") => Some("update"),
        (None, true, "DELETE") => Some("delete"),
        (None, false, "GET") => Some("list"),
        (None, false, "POST") => Some("create"),
        _ => None,
    };
    let Some(action) = action else {
        let allow = match (suffix, item.is_some()) {
            (Some("scores"), _) => "POST",
            (Some("results"), _) => "GET",
            (None, true) => "GET, PUT, DELETE",
            _ => "GET, POST",
        };
        return reply(
            405,
            json!({"error":"method_not_allowed"}),
            Some("application/json"),
            &[("Allow", allow.to_owned())],
        );
    };
    let Some(token) = super::lti_http::token(request.headers()).map(str::to_owned) else {
        return error(401, "invalid_token");
    };
    let canonical_collection = format!("{}/ags/{deployment}/lineitems", base.trim_end_matches('/'));
    let canonical_item = item
        .as_ref()
        .map(|id| format!("{canonical_collection}/{id}"));
    let canonical = canonical_item.as_deref().unwrap_or(&canonical_collection);
    let mut input = json!({});
    let mut query = None;
    let mut p_canonical = None;
    if action == "list" || action == "results" {
        let pairs = request
            .uri()
            .query()
            .map(|query| {
                form_urlencoded::parse(query.as_bytes())
                    .map(|(key, value)| (key.into_owned(), value.into_owned()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        query = Some(pairs);
    } else if matches!(action, "create" | "update" | "score") {
        let expected = if action == "score" { SCORE } else { LINE };
        let content_type = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(str::trim)
            .unwrap_or_default();
        if !content_type.eq_ignore_ascii_case(expected) {
            return error(415, "unsupported_media_type");
        }
        let body = match Limited::new(request.into_body(), 8193).collect().await {
            Ok(body) => body.to_bytes(),
            Err(_) => return error(413, "invalid_request"),
        };
        if body.len() > 8192 {
            return error(413, "invalid_request");
        }
        input = match serde_json::from_slice::<Value>(&body) {
            Ok(value) if value.is_object() => value,
            _ => return error(400, "invalid_request"),
        };
        if matches!(action, "create" | "update") {
            p_canonical = Some(canonical.to_owned());
        }
    }

    let mut request_body = json!({
        "p_deployment":deployment,
        "p_token":token,
        "p_action":action,
        "p_item":item,
        "p_input":input,
    });

    if let Some(query) = query.as_ref() {
        request_body["p_query"] = json!(query);
        request_body["p_page"] = json!(true);
    }
    if let Some(canonical) = p_canonical {
        request_body["p_canonical"] = json!(canonical);
    }
    let encoded = match serde_json::to_vec(&request_body) {
        Ok(body) => body,
        Err(_) => return error(503, "temporarily_unavailable"),
    };
    let result = match worker.call("lti_ags_service", &encoded).await {
        Ok(value) => value,
        Err("42501") => return error(401, "invalid_token"),
        Err("PT404") => return error(404, "not_found"),
        Err(code) if code.starts_with("22") || code == "23514" => {
            return error(400, "invalid_request");
        }
        Err(_) => return error(503, "temporarily_unavailable"),
    };
    if action == "score" || action == "delete" {
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::NO_CONTENT;
        return response;
    }
    if action == "list" || action == "results" {
        let Some(object) = result.as_object() else {
            return error(503, "temporarily_unavailable");
        };
        let Some(rows) = object.get("rows").and_then(Value::as_array) else {
            return error(503, "temporarily_unavailable");
        };
        let Some(input) = object.get("input").and_then(Value::as_object) else {
            return error(503, "temporarily_unavailable");
        };
        let limit = input
            .get("limit")
            .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
            .unwrap_or(100);
        if !(1..=200).contains(&limit) {
            return error(503, "temporarily_unavailable");
        }
        let key = if action == "results" { "userId" } else { "id" };
        if rows.len() > limit as usize
            || rows.iter().any(|row| {
                row.get(key)
                    .and_then(Value::as_str)
                    .is_none_or(|id| !uuid(id))
            })
        {
            return error(503, "temporarily_unavailable");
        }
        let next = object.get("next_after").and_then(Value::as_str);
        if next.is_some_and(|next| {
            !uuid(next)
                || rows.len() != limit as usize
                || rows.last().and_then(|r| r[key].as_str()) != Some(next)
        }) {
            return error(503, "temporarily_unavailable");
        }
        let mut output = Vec::with_capacity(rows.len());
        for row in rows {
            let mut row = row.clone();
            let id = row[key].as_str().unwrap_or_default();
            if action == "results" {
                row["id"] = json!(format!("{canonical}/results/{id}"));
                row["scoreOf"] = json!(canonical);
            } else {
                row["id"] = json!(format!("{canonical_collection}/{id}"));
            }
            output.push(row);
        }
        let mut headers = Vec::new();
        if let Some(next) = next {
            let page_url = if action == "results" {
                format!("{canonical}/results")
            } else {
                canonical.to_owned()
            };
            let mut next_url = match reqwest::Url::parse(&page_url) {
                Ok(url) => url,
                Err(_) => return error(503, "temporarily_unavailable"),
            };
            for (key, value) in input {
                if key == "after" {
                    continue;
                }
                if let Some(value) = value.as_str() {
                    next_url.query_pairs_mut().append_pair(key, value);
                } else {
                    next_url
                        .query_pairs_mut()
                        .append_pair(key, &value.to_string());
                }
            }
            next_url.query_pairs_mut().append_pair("after", next);
            headers.push(("Link", format!("<{}>; rel=\"next\"", next_url)));
        }
        return reply(
            200,
            json!(output),
            Some(if action == "results" { RESULT } else { LIST }),
            &headers,
        );
    }
    if result
        .get("id")
        .and_then(Value::as_str)
        .is_none_or(|id| !uuid(id))
    {
        return error(503, "temporarily_unavailable");
    }
    let id = result["id"].as_str().unwrap();
    let location = format!("{canonical_collection}/{id}");
    let mut body = result;
    body["id"] = json!(location);
    if action == "create" {
        reply(201, body, Some(LINE), &[("Location", location)])
    } else {
        reply(200, body, Some(LINE), &[])
    }
}
