//! Account deletion route contract. Caller identity comes from the already
//! authenticated account session; plans and operation IDs remain opaque.
use super::{deletion_http::Service, invite_auth::uuid};
use serde_json::{Value, json};

pub(super) async fn handle(
    service: &Service,
    token: &str,
    method: &str,
    path: &str,
    query: &str,
    input: &Value,
) -> (u16, Value) {
    match (path, method) {
        ("access", "GET") => match service.read(token, "deletion_access", &json!({})).await {
            Ok(data) => (200, data),
            Err(status) => mapped(status),
        },
        ("operations", "GET") => {
            match service.read(token, "deletion_operations", &json!({})).await {
                Ok(data) => (200, data),
                Err(status) => mapped(status),
            }
        }
        ("resources", "GET") => resources(service, token, query).await,
        ("access" | "operations" | "resources", _) => (405, json!({"error":"method_not_allowed"})),
        ("preview", "POST") => preview(service, token, input).await,
        ("confirm", "POST" | "DELETE") => confirm(service, token, input).await,
        ("preview" | "confirm", _) => (405, json!({"error":"method_not_allowed"})),
        (path, "POST") if path.starts_with("operations/") => {
            let id = &path["operations/".len()..];
            if !input.as_object().is_some_and(|obj| obj.is_empty()) {
                return (400, json!({"error":"invalid_request"}));
            }
            execute(service, token, id).await
        }
        (path, _) if path.starts_with("operations/") => {
            (405, json!({"error":"method_not_allowed"}))
        }
        _ => (404, json!({"error":"not_found"})),
    }
}

async fn resources(service: &Service, token: &str, query: &str) -> (u16, Value) {
    let pairs = form_urlencoded::parse(query.trim_start_matches('?').as_bytes())
        .into_owned()
        .collect::<Vec<_>>();
    let kind = first(&pairs, "kind").unwrap_or("");
    let search = first(&pairs, "q").unwrap_or("");
    let cursor = first(&pairs, "cursor");
    let limit = first(&pairs, "limit").map_or(25.0, js_number);
    if !valid_kind(kind)
        || search.encode_utf16().count() > 120
        || cursor.is_some_and(|id| !uuid(id))
        || !limit.is_finite()
        || limit.fract() != 0.0
        || !(1.0..=100.0).contains(&limit)
    {
        return (400, json!({"error":"invalid_request"}));
    }
    let args = json!({
        "p_kind":kind,
        "p_query":search,
        "p_cursor":cursor,
        "p_limit":limit as i32
    });
    match service.read(token, "deletion_resources", &args).await {
        Ok(data) => (200, data),
        Err(status) => mapped(status),
    }
}

async fn preview(service: &Service, token: &str, input: &Value) -> (u16, Value) {
    let Some(fields) = input.as_object() else {
        return (400, json!({"error":"invalid_request"}));
    };
    if fields
        .keys()
        .any(|key| !matches!(key.as_str(), "kind" | "id"))
    {
        return (400, json!({"error":"invalid_request"}));
    }
    let (Some(kind), Some(id)) = (
        input.get("kind").and_then(Value::as_str),
        input.get("id").and_then(Value::as_str),
    ) else {
        return (400, json!({"error":"invalid_request"}));
    };
    if !valid_kind(kind) || !uuid(id) {
        return (400, json!({"error":"invalid_request"}));
    }
    match service
        .removal(token, "deletion_preview", &json!({"p_kind":kind,"p_id":id}))
        .await
    {
        Ok(data) => (200, data),
        Err(status) => mapped(status),
    }
}

async fn confirm(service: &Service, token: &str, input: &Value) -> (u16, Value) {
    let Some(fields) = input.as_object() else {
        return (400, json!({"error":"invalid_request"}));
    };
    if fields
        .keys()
        .any(|key| !matches!(key.as_str(), "plan_id" | "request_id" | "confirmation"))
    {
        return (400, json!({"error":"invalid_request"}));
    }
    let (Some(plan_id), Some(request_id), Some(confirmation)) = (
        input.get("plan_id").and_then(Value::as_str),
        input.get("request_id").and_then(Value::as_str),
        input.get("confirmation").and_then(Value::as_str),
    ) else {
        return (400, json!({"error":"invalid_request"}));
    };
    if !uuid(plan_id) || !uuid(request_id) || confirmation != "DELETE" {
        return (400, json!({"error":"invalid_request"}));
    }
    let confirmed = match service
        .removal(
            token,
            "deletion_confirm",
            &json!({
                "p_plan_id":plan_id,
                "p_request_id":request_id,
                "p_confirmation":confirmation
            }),
        )
        .await
    {
        Ok(data) => data,
        Err(status) => return mapped(status),
    };
    if !confirmed.is_object() || !confirmed["operation_id"].as_str().is_some_and(uuid) {
        return (503, json!({"error":"deletion_unavailable"}));
    }
    if confirmed["status"] == "completed" {
        return (200, confirmed);
    }
    let operation = confirmed["operation_id"].as_str().unwrap_or_default();
    match service
        .removal(
            token,
            "deletion_execution",
            &json!({"p_operation_id":operation}),
        )
        .await
    {
        Ok(result) => status_result(result),
        Err(403) => mapped(403),
        Err(_) => {
            let mut pending = confirmed;
            pending["status"] = json!("pending");
            (202, pending)
        }
    }
}

async fn execute(service: &Service, token: &str, id: &str) -> (u16, Value) {
    if !uuid(id) {
        return (400, json!({"error":"invalid_request"}));
    }
    match service
        .removal(token, "deletion_execution", &json!({"p_operation_id":id}))
        .await
    {
        Ok(result) => status_result(result),
        Err(status) => mapped(status),
    }
}

fn status_result(result: Value) -> (u16, Value) {
    if result["status"] == "completed" {
        (200, result)
    } else {
        (202, result)
    }
}

fn mapped(status: u16) -> (u16, Value) {
    match status {
        403 => (403, json!({"error":"permission_required"})),
        400 => (400, json!({"error":"invalid_request"})),
        409 => (409, json!({"error":"deletion_conflict"})),
        _ => (503, json!({"error":"deletion_unavailable"})),
    }
}

fn first<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn valid_kind(value: &str) -> bool {
    (1..=40).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
}

fn js_number(value: &str) -> f64 {
    let value = value.trim();
    if value.is_empty() {
        return 0.0;
    }
    if let Some(hex) = value
        .strip_prefix("0x")
        .or_else(|| value.strip_prefix("0X"))
    {
        return u64::from_str_radix(hex, 16).map_or(f64::NAN, |n| n as f64);
    }
    if let Some(binary) = value
        .strip_prefix("0b")
        .or_else(|| value.strip_prefix("0B"))
    {
        return u64::from_str_radix(binary, 2).map_or(f64::NAN, |n| n as f64);
    }
    if let Some(octal) = value
        .strip_prefix("0o")
        .or_else(|| value.strip_prefix("0O"))
    {
        return u64::from_str_radix(octal, 8).map_or(f64::NAN, |n| n as f64);
    }
    value.parse().unwrap_or(f64::NAN)
}
