use super::super::Failure;
use axum::http::StatusCode;
use serde_json::{Value, json};

const MAX_QUERY: usize = 16 * 1024;

pub(super) fn project(
    path: &str,
    method: &str,
    query: Option<&str>,
    payload: Value,
) -> Result<(&'static str, Value), Failure> {
    match path {
        "/functions/v1/accounts/v1/me" => match method {
            "GET" => Ok(("account_me", json!({}))),
            "PATCH" => {
                object(&payload)?;
                Ok(("save_account_profile", json!({"p_payload":payload})))
            }
            _ => Err(method_not_allowed()),
        },
        "/functions/v1/accounts/v1/roles" => {
            if method != "GET" {
                return Err(method_not_allowed());
            }
            ensure_empty_query(query)?;
            Ok(("account_role_catalog", json!({})))
        }
        "/functions/v1/accounts/v1/users" => match method {
            "POST" => Err(method_not_allowed()),
            "GET" => users(query),
            _ => Err(method_not_allowed()),
        },
        _ => project_target(path, method, payload),
    }
}

fn users(query: Option<&str>) -> Result<(&'static str, Value), Failure> {
    let query = query.unwrap_or_default();
    if query.len() > MAX_QUERY {
        return Err(invalid());
    }
    let mut limit = None;
    let mut offset = None;
    let mut search = None;
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "limit" if limit.is_none() => limit = Some(parse_int(&value)?),
            "offset" if offset.is_none() => offset = Some(parse_int(&value)?),
            "q" if search.is_none() => search = Some(value.into_owned()),
            _ => return Err(invalid()),
        }
    }
    let limit = limit.unwrap_or(50);
    let offset = offset.unwrap_or(0);
    let search = search.unwrap_or_default();
    if !(1..=100).contains(&limit)
        || !(0..=100_000).contains(&offset)
        || search.encode_utf16().count() > 120
    {
        return Err(invalid());
    }
    Ok((
        "account_users",
        json!({"p_search":search,"p_limit":limit,"p_offset":offset}),
    ))
}

fn project_target(
    path: &str,
    method: &str,
    payload: Value,
) -> Result<(&'static str, Value), Failure> {
    if let Some((user, organisation)) = path
        .strip_prefix("/functions/v1/accounts/v1/users/")
        .and_then(|tail| tail.split_once("/organisations/"))
    {
        if !uuid(user) || !uuid(organisation) || organisation.contains('/') {
            return Err(invalid());
        }
        let remove = match method {
            "PUT" => false,
            "DELETE" => true,
            _ => return Err(method_not_allowed()),
        };
        return Ok((
            "manage_client_organisation",
            json!({"p_user_id":user,"p_organisation_id":organisation,"p_remove":remove}),
        ));
    }
    if let Some((user, kind)) = path
        .strip_prefix("/functions/v1/accounts/v1/users/")
        .and_then(|tail| tail.split_once('/'))
    {
        if !uuid(user) || user.contains('/') {
            return Err(invalid());
        }
        match kind {
            "roles" => {
                if method != "PUT" {
                    return Err(method_not_allowed());
                }
                object(&payload)?;
                let request = serde_json::to_vec(&json!({"target":user,"input":payload}))
                    .map_err(|_| invalid())?;
                let command =
                    luminovia_backend::invoice_repository::identity_worker::role_command(&request);
                let name = command
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(invalid)?;
                let args = command
                    .get("args")
                    .filter(|value| value.is_object())
                    .ok_or_else(invalid)?;
                if args.get("p_user_id").and_then(Value::as_str) != Some(user) {
                    return Err(invalid());
                }
                let operation = match name {
                    "set_account_roles_checked" => "set_account_roles_checked",
                    "set_roles_with_participant_company" => "set_roles_with_participant_company",
                    "set_account_roles" => "set_account_roles",
                    "set_account_roles_with_organisation" => "set_account_roles_with_organisation",
                    _ => return Err((StatusCode::SERVICE_UNAVAILABLE, "service_unavailable")),
                };
                return Ok((operation, args.clone()));
            }
            "status" => {
                if method != "PATCH" {
                    return Err(method_not_allowed());
                }
                let fields = object(&payload)?;
                if fields.keys().any(|key| key != "active") {
                    return Err(invalid());
                }
                let active = payload
                    .get("active")
                    .and_then(Value::as_bool)
                    .ok_or_else(invalid)?;
                return Ok((
                    "set_user_active",
                    json!({"p_user_id":user,"p_active":active}),
                ));
            }
            _ => {}
        }
    }
    Err((StatusCode::NOT_FOUND, "not_found"))
}

fn object(value: &Value) -> Result<&serde_json::Map<String, Value>, Failure> {
    value.as_object().ok_or_else(invalid)
}

fn ensure_empty_query(query: Option<&str>) -> Result<(), Failure> {
    if query.is_some_and(|query| !query.is_empty()) {
        Err(invalid())
    } else {
        Ok(())
    }
}

fn parse_int(value: &str) -> Result<i64, Failure> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    value.parse().map_err(|_| invalid())
}

fn uuid(value: &str) -> bool {
    value.len() == 36
        && [8, 13, 18, 23]
            .into_iter()
            .all(|index| value.as_bytes()[index] == b'-')
        && value.bytes().enumerate().all(|(index, byte)| {
            [8, 13, 18, 23].contains(&index)
                || byte.is_ascii_digit()
                || (b'a'..=b'f').contains(&byte)
                || (b'A'..=b'F').contains(&byte)
        })
}

fn invalid() -> Failure {
    (StatusCode::BAD_REQUEST, "invalid_request")
}

fn method_not_allowed() -> Failure {
    (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
}
