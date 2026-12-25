//! Direct account aliases. Academy provisioning, deletion and invitation
//! delivery have separate authority and remain outside this router.
mod command {
    use super::super::Failure;
    use axum::http::StatusCode;
    use luminovia_domain::identifiers::is_uuid_any_case;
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
            if !is_uuid_any_case(user)
                || !is_uuid_any_case(organisation)
                || organisation.contains('/')
            {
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
            if !is_uuid_any_case(user) || user.contains('/') {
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
                        luminovia_db::invoice_repository::identity_worker::role_command(&request);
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
                        "set_roles_with_participant_company" => {
                            "set_roles_with_participant_company"
                        }
                        "set_account_roles" => "set_account_roles",
                        "set_account_roles_with_organisation" => {
                            "set_account_roles_with_organisation"
                        }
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

    fn invalid() -> Failure {
        (StatusCode::BAD_REQUEST, "invalid_request")
    }

    pub(super) fn allowed_methods(path: &str) -> Option<&'static str> {
        match path {
            "/functions/v1/accounts/v1/me" => Some("GET, PATCH, OPTIONS"),
            "/functions/v1/accounts/v1/roles" | "/functions/v1/accounts/v1/users" => {
                Some("GET, OPTIONS")
            }
            _ => {
                if let Some((user, organisation)) = path
                    .strip_prefix("/functions/v1/accounts/v1/users/")
                    .and_then(|tail| tail.split_once("/organisations/"))
                {
                    return (is_uuid_any_case(user)
                        && is_uuid_any_case(organisation)
                        && !organisation.contains('/'))
                    .then_some("PUT, DELETE, OPTIONS");
                }
                if let Some((user, kind)) = path
                    .strip_prefix("/functions/v1/accounts/v1/users/")
                    .and_then(|tail| tail.split_once('/'))
                    && is_uuid_any_case(user)
                    && !user.contains('/')
                {
                    return match kind {
                        "roles" => Some("PUT, OPTIONS"),
                        "status" => Some("PATCH, OPTIONS"),
                        _ => None,
                    };
                }
                None
            }
        }
    }

    fn method_not_allowed() -> Failure {
        (StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed")
    }
}
mod input {
    use axum::{body::to_bytes, extract::Request, http::StatusCode};
    use serde_json::Value;
    use std::time::Duration;

    const MAX_BODY: usize = 16 * 1024;

    pub(super) async fn payload(request: Request) -> Result<Value, super::Failure> {
        let method = request.method().clone();
        if !(method == axum::http::Method::PATCH
            || (method == axum::http::Method::PUT && request.uri().path().ends_with("/roles")))
        {
            return Ok(Value::Null);
        }
        let content_type = request
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split(';').next())
            .map(str::trim);
        if !content_type.is_some_and(|s| s.eq_ignore_ascii_case("application/json")) {
            return Err((StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required"));
        }
        let body = tokio::time::timeout(
            Duration::from_secs(8),
            to_bytes(request.into_body(), MAX_BODY + 1),
        )
        .await
        .map_err(|_| (StatusCode::SERVICE_UNAVAILABLE, "service_unavailable"))?
        .map_err(|_| (StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"))?;
        if body.len() > MAX_BODY {
            return Err((StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"));
        }
        let value: Value = serde_json::from_slice(&body)
            .map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))?;
        if !value.is_object() {
            return Err((StatusCode::BAD_REQUEST, "invalid_request"));
        }
        Ok(value)
    }
}
mod response {
    use axum::{
        body::to_bytes,
        http::{StatusCode, header},
        response::{IntoResponse, Response},
    };
    use luminovia_domain::problem::{ApiError, PROBLEM_JSON};
    use serde_json::Value;

    const BODY_LIMIT: usize = 16 * 1024;

    pub(super) async fn translate(
        operation: &str,
        response: Response,
        request_id: u64,
    ) -> Response {
        let status = response.status();
        if status == StatusCode::NO_CONTENT {
            return (
                StatusCode::OK,
                [(header::CONTENT_TYPE, "application/json")],
                "null",
            )
                .into_response();
        }
        let json_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .map(str::trim)
            .is_some_and(|v| {
                v.eq_ignore_ascii_case("application/json") || v.eq_ignore_ascii_case(PROBLEM_JSON)
            });
        if !json_type {
            return failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                request_id,
            );
        }
        // The directory may contain 100 accounts. Stream a successful internal
        // JSON body without the small diagnostic limit or a second serialization.
        if status.is_success() {
            return (
                [(header::CONTENT_TYPE, "application/json")],
                response.into_body(),
            )
                .into_response();
        }
        if status == StatusCode::UNAUTHORIZED {
            return failure(
                StatusCode::UNAUTHORIZED,
                "authentication_required",
                request_id,
            );
        }
        let bytes = match to_bytes(response.into_body(), BODY_LIMIT).await {
            Ok(bytes) => bytes,
            Err(_) => {
                return failure(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "service_unavailable",
                    request_id,
                );
            }
        };
        let code = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.get("code")?.as_str().map(str::to_owned));
        if operation == "set_account_roles_checked"
            && matches!(code.as_deref(), Some("PT409" | "revision_conflict"))
        {
            return failure(StatusCode::CONFLICT, "account_access_conflict", request_id);
        }
        match code.as_deref() {
            Some("PT412" | "PT428") => failure(
                StatusCode::UNAUTHORIZED,
                "authentication_required",
                request_id,
            ),
            Some("42501") => failure(StatusCode::FORBIDDEN, "permission_required", request_id),
            Some("22023" | "23514" | "23505" | "invalid_arguments") => {
                failure(StatusCode::BAD_REQUEST, "invalid_request", request_id)
            }
            _ => failure(
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                request_id,
            ),
        }
    }

    fn failure(status: StatusCode, error: &str, request_id: u64) -> Response {
        ApiError::from_slug(status, error)
            .with_request_id(request_id)
            .into_response()
    }
}
use super::{Failure, forward};
use axum::{
    extract::Request,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};

pub(super) const PREFIX: &str = "/functions/v1/accounts/v1/";

pub(super) async fn dispatch(
    request: Request,
    next: Next,
    headers: &mut HeaderMap,
    request_id: u64,
) -> Result<Response, Failure> {
    if headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN) {
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, PATCH, PUT, POST, DELETE, OPTIONS"),
        );
    }
    let method = request.method().clone();
    if method == Method::OPTIONS {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let auth = super::super::bearer(request.headers())
        .filter(|value| !value.as_bytes()[7..].starts_with(b"lvp_"))
        .ok_or((StatusCode::UNAUTHORIZED, "authentication_required"))?;
    let uri = request.uri().clone();
    if uri.path() == "/functions/v1/accounts/v1/sessions/current" {
        if method == Method::DELETE {
            return Ok(next.run(request).await);
        }
        headers.insert(header::ALLOW, HeaderValue::from_static("DELETE, OPTIONS"));
        return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
    }
    let payload = input::payload(request).await?;
    let (operation, args) =
        match command::project(uri.path(), method.as_str(), uri.query(), payload) {
            Ok(projected) => projected,
            Err(err @ (StatusCode::METHOD_NOT_ALLOWED, _)) => {
                if let Some(allow) = command::allowed_methods(uri.path()) {
                    headers.insert(header::ALLOW, HeaderValue::from_static(allow));
                }
                return Err(err);
            }
            Err(err) => return Err(err),
        };
    let body =
        serde_json::to_vec(&args).map_err(|_| (StatusCode::BAD_REQUEST, "invalid_request"))?;
    let result = forward(
        next,
        operation,
        auth,
        body,
        method == Method::GET,
        request_id,
        false,
    )
    .await?;
    Ok(response::translate(operation, result, request_id).await)
}

#[cfg(test)]
mod tests {
    use super::command::allowed_methods;

    #[test]
    fn accounts_allowed_methods_match_routes() {
        let uid = "11111111-1111-4111-8111-111111111111";
        let org = "22222222-2222-4222-8222-222222222222";
        assert_eq!(
            allowed_methods("/functions/v1/accounts/v1/me"),
            Some("GET, PATCH, OPTIONS")
        );
        assert_eq!(
            allowed_methods("/functions/v1/accounts/v1/roles"),
            Some("GET, OPTIONS")
        );
        assert_eq!(
            allowed_methods("/functions/v1/accounts/v1/users"),
            Some("GET, OPTIONS")
        );
        assert_eq!(
            allowed_methods(&format!(
                "/functions/v1/accounts/v1/users/{uid}/organisations/{org}"
            )),
            Some("PUT, DELETE, OPTIONS")
        );
        assert_eq!(
            allowed_methods(&format!("/functions/v1/accounts/v1/users/{uid}/roles")),
            Some("PUT, OPTIONS")
        );
        assert_eq!(
            allowed_methods(&format!("/functions/v1/accounts/v1/users/{uid}/status")),
            Some("PATCH, OPTIONS")
        );
        assert_eq!(allowed_methods("/functions/v1/accounts/v1/unknown"), None);
    }
}
