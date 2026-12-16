//! Native lecturer invitation HTTP ingress. The caller session remains on the
//! authenticated Rust API boundary; only the delivery worker uses admin Auth.
use super::single_header;
use super::{
    invite_auth::{InviteAuth, InviteError},
    invite_store::InviteStore,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{io, sync::Arc};
use tokio::{net::UnixStream, sync::Semaphore};

const ROUTE: &str = "/functions/v1/invite-lecturer";
const MAX_BODY: usize = 2048;

pub(super) async fn serve(
    stream: UnixStream,
    store: Arc<InviteStore>,
    auth: Arc<InviteAuth>,
    delivery: Arc<Semaphore>,
    enabled: bool,
    accounts: bool,
) {
    let service = service_fn(move |request| {
        let store = store.clone();
        let auth = auth.clone();
        let delivery = delivery.clone();
        async move {
            Ok::<_, io::Error>(handle(request, store, auth, delivery, enabled, accounts).await)
        }
    });
    let mut connection = http1::Builder::new();
    connection.keep_alive(false);
    let _ = connection
        .serve_connection(TokioIo::new(stream), service)
        .await;
}

async fn handle(
    request: Request<Incoming>,
    store: Arc<InviteStore>,
    auth: Arc<InviteAuth>,
    delivery: Arc<Semaphore>,
    enabled: bool,
    accounts: bool,
) -> Response<Full<Bytes>> {
    let account_path = accounts
        .then(|| {
            request
                .uri()
                .path()
                .strip_prefix("/functions/v1/accounts/v1/")
        })
        .flatten()
        .map(str::to_owned);
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || (account_path.is_none() && request.uri().path() != ROUTE)
    {
        return reply(StatusCode::NOT_FOUND, json!({"error":"not_found"}), None);
    }
    let headers = request.headers();
    let origin = single_header(headers, "origin");
    let allowed_origin = origin.filter(|value| *value == store.origin());
    if allowed_origin.is_none() && (account_path.is_none() || headers.contains_key("origin")) {
        return reply(
            StatusCode::FORBIDDEN,
            json!({"error":"origin_not_allowed"}),
            None,
        );
    }
    let mut response_headers = allowed_origin.map(cors_headers).unwrap_or_default();
    response_headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response_headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    match request.method().as_str() {
        "OPTIONS" => return response(StatusCode::NO_CONTENT, Bytes::new(), response_headers),
        "POST" => {}
        _ => {
            response_headers.insert(header::ALLOW, HeaderValue::from_static("POST, OPTIONS"));
            return json_response(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({"error":"method_not_allowed"}),
                response_headers,
            );
        }
    }
    if !enabled && account_path.is_none() {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"invitations_disabled"}),
            response_headers,
        );
    }
    let bearer = match single_header(headers, "authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 16384
                && !value.starts_with("sb_secret_")
                && !value
                    .bytes()
                    .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        }) {
        Some(value) => value.to_owned(),
        None => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"authentication_required"}),
                response_headers,
            );
        }
    };
    if let Some(path) = account_path {
        let media = single_header(headers, "content-type")
            .and_then(|v| v.split(';').next())
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"));
        let fail = |code, error: &str| {
            json_response(code, json!({"error":error}), response_headers.clone())
        };
        if !media {
            return fail(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json_required");
        }
        let bytes = match Limited::new(request.into_body(), 16384).collect().await {
            Ok(data) => data.to_bytes(),
            Err(_) => return fail(StatusCode::PAYLOAD_TOO_LARGE, "request_too_large"),
        };
        let Ok(input) = serde_json::from_slice::<Value>(&bytes) else {
            return fail(StatusCode::BAD_REQUEST, "invalid_request");
        };
        let Ok(permit) = delivery.try_acquire_owned() else {
            return fail(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
        };
        let task = tokio::spawn(async move {
            let _slot = permit;
            dispatch_account(&store, &auth, &bearer, &input, &path, enabled).await
        });
        let Ok((code, data)) = task.await else {
            return fail(StatusCode::SERVICE_UNAVAILABLE, "service_unavailable");
        };
        return json_response(
            StatusCode::from_u16(code).unwrap_or(StatusCode::SERVICE_UNAVAILABLE),
            data,
            response_headers,
        );
    }
    match store.can_invite(&bearer).await {
        Ok(true) => {}
        Ok(false) | Err(401 | 403) => {
            return json_response(
                StatusCode::FORBIDDEN,
                json!({"error":"permission_required"}),
                response_headers,
            );
        }
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"error":"invitation_unavailable"}),
                response_headers,
            );
        }
    };
    let bytes = match Limited::new(request.into_body(), MAX_BODY).collect().await {
        Ok(body) => body.to_bytes(),
        Err(_) => {
            return json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({"error":"request_too_large"}),
                response_headers,
            );
        }
    };
    let Ok(input) = serde_json::from_slice::<Value>(&bytes) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            response_headers,
        );
    };
    let Some(input) = super::account_invite::normalized("lecturer", &input) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            response_headers,
        );
    };
    let Ok(permit) = delivery.try_acquire_owned() else {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"invitation_unavailable"}),
            response_headers,
        );
    };
    // A disconnected browser must not strand an already committed reservation.
    // Keep the entire sequence in a bounded task before issuing the first write.
    let task = tokio::spawn(async move {
        let _slot = permit;
        reserve_and_send(&store, &auth, &bearer, &input).await
    });
    let (status, body) = task.await.ok().and_then(Result::ok).unwrap_or_else(|| {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"invitation_unavailable"}),
        )
    });
    json_response(status, body, response_headers)
}

#[derive(serde::Deserialize)]
struct Reservation {
    http: u16,
    body: Value,
    delivery: Option<Delivery>,
}

#[derive(serde::Deserialize)]
struct Delivery {
    idempotency_key: String,
    email: String,
    display_name: String,
}

async fn reserve_and_send(
    store: &InviteStore,
    auth: &InviteAuth,
    bearer: &str,
    input: &Value,
) -> Result<(StatusCode, Value), ()> {
    deliver(
        store.reserve(bearer, input).await,
        input,
        async |email| auth.invite(email).await,
        async |sent, args| store.complete(sent, args).await,
    )
    .await
}

// A fresh reservation is the only result that can authorize a send. Never
// forward arbitrary internal reservation fields to the browser.
async fn deliver(
    plan: Result<Value, u16>,
    input: &Value,
    send: impl AsyncFnOnce(&str) -> Result<String, InviteError>,
    complete: impl AsyncFnOnce(bool, &Value) -> Result<(), u16>,
) -> Result<(StatusCode, Value), ()> {
    let plan = match plan {
        Ok(plan) => plan,
        Err(401 | 403) => {
            return Ok((
                StatusCode::FORBIDDEN,
                json!({"error":"permission_required"}),
            ));
        }
        Err(_) => return Err(()),
    };
    let Reservation {
        http,
        body,
        delivery,
    } = serde_json::from_value(plan).map_err(|_| ())?;
    if http == 400 && body["error"] == "invalid_request" && delivery.is_none() {
        return Ok((StatusCode::BAD_REQUEST, json!({"error":"invalid_request"})));
    }
    let status = body["status"].as_str().ok_or(())?;
    match (http, status) {
        (200, "reserved") => {}
        (200, "already_sent" | "in_progress" | "failed")
        | (409, "idempotency_conflict")
        | (429, "throttled")
            if delivery.is_none() =>
        {
            let mut result = json!({"status":status});
            if let Some(id) = body.get("invitation_id") {
                result["invitation_id"] = json!(id.as_str().filter(|v| super::uuid(v)).ok_or(())?);
            }
            return Ok((StatusCode::from_u16(http).map_err(|_| ())?, result));
        }
        _ => return Err(()),
    }
    let id = body["invitation_id"]
        .as_str()
        .filter(|v| super::uuid(v))
        .ok_or(())?;
    let delivery = delivery.ok_or(())?;
    if input["email"] != delivery.email
        || input["display_name"] != delivery.display_name
        || input["idempotency_key"] != delivery.idempotency_key
    {
        return Err(());
    }
    let (sent, args) = match send(&delivery.email).await {
        Ok(user_id) => (
            true,
            json!({"p_invitation_id":id,"p_user_id":user_id,"p_display_name":delivery.display_name,"p_success":true}),
        ),
        Err(error) => (
            false,
            json!({"p_invitation_id":id,"p_definite_rejection":matches!(error,InviteError::Rejected)}),
        ),
    };
    complete(sent, &args).await.map_err(|_| ())?;
    let (status, state) = if sent {
        (StatusCode::OK, "sent")
    } else {
        (StatusCode::BAD_GATEWAY, "failed")
    };
    Ok((status, json!({"status":state,"invitation_id":id})))
}

fn cors_headers(origin: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization,apikey,content-type,x-client-info"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("POST, OPTIONS"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    headers
}

fn reply(status: StatusCode, body: Value, headers: Option<HeaderMap>) -> Response<Full<Bytes>> {
    json_response(status, body, headers.unwrap_or_default())
}

fn json_response(status: StatusCode, body: Value, mut headers: HeaderMap) -> Response<Full<Bytes>> {
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response(status, Bytes::from(body.to_string()), headers)
}

fn response(status: StatusCode, body: Bytes, mut headers: HeaderMap) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(body));
    *response.status_mut() = status;
    *response.headers_mut() = std::mem::take(&mut headers);
    response
}

async fn dispatch_account(
    store: &InviteStore,
    auth: &InviteAuth,
    token: &str,
    input: &Value,
    path: &str,
    enabled: bool,
) -> (u16, Value) {
    let parts = path.split('/').collect::<Vec<_>>();
    match parts.as_slice() {
        ["academy", kind @ ("users" | "company-invitations")] => {
            return super::academy_invite::handle(
                store,
                auth,
                token,
                input,
                *kind == "company-invitations",
                None,
                enabled,
            )
            .await;
        }
        ["academy", "invitations", id, "retry"] => {
            return super::academy_invite::handle(
                store,
                auth,
                token,
                input,
                false,
                Some(id),
                enabled,
            )
            .await;
        }
        ["users"] if store.creation_enabled() => {}
        ["invitations"] | ["company-participant-invitations"] | ["invitations", _, "retry"] => {}
        _ => return (404, json!({"error":"not_found"})),
    }
    match store.rpc(token, "account_me", &json!({})).await {
        Ok(v) if v.is_object() => {}
        Err(401 | 403) | Ok(_) => return (401, json!({"error":"authentication_required"})),
        Err(_) => return (503, json!({"error":"service_unavailable"})),
    }
    if path == "users" {
        return super::account_create::handle(store, auth, token, input).await;
    }
    if !enabled {
        return (503, json!({"error":"invitations_disabled"}));
    }
    if path == "company-participant-invitations" {
        super::company_invite::handle(store, auth, token, input).await
    } else {
        super::account_invite::handle(store, auth, token, input, parts.get(1).copied()).await
    }
}

#[cfg(test)]
#[path = "invite_tests.rs"]
mod tests;
