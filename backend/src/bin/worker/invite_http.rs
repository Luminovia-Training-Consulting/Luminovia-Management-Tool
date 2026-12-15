//! Native lecturer invitation HTTP ingress. The caller session remains on the
//! authenticated Rust API boundary; only the delivery worker uses admin Auth.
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
) {
    let service = service_fn(move |request| {
        let store = store.clone();
        let auth = auth.clone();
        let delivery = delivery.clone();
        async move { Ok::<_, io::Error>(handle(request, store, auth, delivery, enabled).await) }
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
) -> Response<Full<Bytes>> {
    if request.uri().authority().is_some()
        || request.uri().scheme().is_some()
        || request.uri().path() != ROUTE
    {
        return reply(StatusCode::NOT_FOUND, json!({"error":"not_found"}), None);
    }
    let headers = request.headers();
    let origin = single_header(headers, "origin");
    let allowed_origin = origin.filter(|value| *value == store.origin());
    if allowed_origin.is_none() {
        return reply(
            StatusCode::FORBIDDEN,
            json!({"error":"origin_not_allowed"}),
            None,
        );
    }
    let mut response_headers = cors_headers(allowed_origin.unwrap_or_default());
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
    if !enabled {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"error":"invitations_disabled"}),
            response_headers,
        );
    }
    let bearer = match single_header(headers, "authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|value| !value.is_empty() && !value.bytes().any(|b| b.is_ascii_whitespace()))
    {
        Some(value) => value.to_owned(),
        None => {
            return json_response(
                StatusCode::UNAUTHORIZED,
                json!({"error":"authentication_required"}),
                response_headers,
            );
        }
    };
    let permissions = match store.permissions(&bearer).await {
        Ok(permissions) => permissions,
        Err(401 | 403) => {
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
    if !permissions
        .iter()
        .any(|permission| permission == "users.manage")
    {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"error":"permission_required"}),
            response_headers,
        );
    }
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
    if !input.as_object().is_some_and(|fields| {
        fields.iter().all(|(name, v)| {
            matches!(name.as_str(), "email" | "display_name" | "idempotency_key") && v.is_string()
        })
    }) {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"error":"invalid_request"}),
            response_headers,
        );
    }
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
    email: String,
    display_name: String,
}

async fn reserve_and_send(
    store: &InviteStore,
    auth: &InviteAuth,
    bearer: &str,
    input: &Value,
) -> Result<(StatusCode, Value), ()> {
    let plan = match store.reserve(bearer, input).await {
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
    if !matches!(http, 200 | 400 | 409 | 429) || !body.is_object() {
        return Err(());
    }
    if body["status"] != "reserved" {
        return Ok((StatusCode::from_u16(http).map_err(|_| ())?, body));
    }
    if http != 200 {
        return Err(());
    }
    let id = body["invitation_id"]
        .as_str()
        .filter(|v| super::invite_auth::uuid(v))
        .ok_or(())?;
    let delivery = delivery.ok_or(())?;
    let (sent, args) = match auth.invite(&delivery.email).await {
        Ok(user_id) => (
            true,
            json!({"p_invitation_id":id,"p_user_id":user_id,"p_display_name":delivery.display_name,"p_success":true}),
        ),
        Err(error) => (
            false,
            json!({"p_invitation_id":id,"p_definite_rejection":matches!(error,InviteError::Rejected)}),
        ),
    };
    store.complete(sent, &args).await.map_err(|_| ())?;
    let (status, state) = if sent {
        (StatusCode::OK, "sent")
    } else {
        (StatusCode::BAD_GATEWAY, "failed")
    };
    Ok((status, json!({"status":state,"invitation_id":id})))
}

fn single_header<'a>(headers: &'a HeaderMap, name: &'static str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    value.to_str().ok()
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
