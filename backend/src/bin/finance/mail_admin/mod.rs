//! Only a session-authorized ticket can enter the private relay. A message
//! recipient, when requested, comes from the same verified Auth response.
mod relay;
mod request;
use super::DashboardRepository;
use axum::{
    Extension, Json, Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use luminovia_backend::invoice_repository::{InvoiceRepository, PortalRequest, ReadError};
use request::Command;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Semaphore;

struct Admin {
    auth: DashboardRepository,
    origin: HeaderValue,
    invitations: bool,
    relay: Option<relay::Relay>,
    capacity: Semaphore,
}
type AppState = (DashboardRepository, Arc<Semaphore>);
pub(super) fn configure(
    router: Router<AppState>,
    base: &str,
    auth: DashboardRepository,
) -> Result<Router<AppState>, &'static str> {
    let invalid = "Invalid mail administration configuration";
    let invitations = match std::env::var("LUMINOVIA_MAIL_ADMIN_INVITES").as_deref() {
        Err(std::env::VarError::NotPresent) => return Ok(router),
        Ok("true") => true,
        Ok("false") => false,
        _ => return Err(invalid),
    };
    let origin = crate::account_auth::endpoint(base)
        .ok_or(invalid)?
        .origin()
        .ascii_serialization();
    let admin = Admin {
        auth,
        origin: HeaderValue::from_str(&origin).map_err(|_| invalid)?,
        invitations,
        // Status remains available when the optional test relay is down, as
        // it does in the Edge handler. POST checks fail closed below.
        relay: relay::Relay::load()
            .map_err(|_| {
                eprintln!(
                    "Mail connection checks disabled: relay credentials or client unavailable"
                );
            })
            .ok(),
        capacity: Semaphore::new(4),
    };
    Ok(router.route(
        "/functions/v1/mail-admin",
        any(handle).with_state(Arc::new(admin)),
    ))
}

type Failure = (StatusCode, &'static str);
const UNAVAILABLE: Failure = (StatusCode::SERVICE_UNAVAILABLE, "test_unavailable");
const UNAUTHORIZED: Failure = (StatusCode::UNAUTHORIZED, "authentication_required");
const DENIED: Failure = (StatusCode::FORBIDDEN, "permission_denied");
async fn handle(
    State(admin): State<Arc<Admin>>,
    Extension(reader): Extension<InvoiceRepository>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if origin.is_some_and(|value| value != admin.origin) || origins.next().is_some() {
        return (
            StatusCode::FORBIDDEN,
            [
                (header::CACHE_CONTROL, "no-store"),
                (header::VARY, "Origin"),
            ],
            Json(json!({"error":"origin_not_allowed"})),
        )
            .into_response();
    }
    let mut response = if method == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        match admin.dispatch(&reader, &method, &headers, &body).await {
            Ok(data) => Json(data).into_response(),
            Err((status, error)) => (status, Json(json!({"error":error}))).into_response(),
        }
    };
    let output = response.headers_mut();
    output.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    output.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin {
        output.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        if method == Method::OPTIONS {
            output.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, OPTIONS"),
            );
            output.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("authorization, apikey, content-type, x-client-info"),
            );
            output.insert(
                header::ACCESS_CONTROL_MAX_AGE,
                HeaderValue::from_static("600"),
            );
        }
    }
    response
}

impl Admin {
    async fn dispatch(
        &self,
        reader: &InvoiceRepository,
        method: &Method,
        headers: &HeaderMap,
        body: &[u8],
    ) -> Result<Value, Failure> {
        if !matches!(*method, Method::GET | Method::POST) {
            return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
        }
        let bearer = super::bearer(headers)
            .filter(|v| v.as_bytes().starts_with(b"Bearer ") && v.as_bytes().len() >= 27)
            .ok_or(UNAUTHORIZED)?;
        let command = request::parse(method, headers, body)
            .ok_or((StatusCode::BAD_REQUEST, "invalid_request"))?;
        let _permit = self.capacity.try_acquire().map_err(|_| UNAVAILABLE)?;
        let (session, email) = self.auth.session_with_email(bearer).await.map_err(|s| {
            if matches!(s, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                UNAUTHORIZED
            } else {
                UNAVAILABLE
            }
        })?;
        let (query, recipient) = match command {
            Command::Status => (
                PortalRequest::parse("/rest/v1/rpc/get_mail_configuration", b"{}"),
                None,
            ),
            Command::Check {
                protocol,
                send_to_self,
            } => {
                if self.relay.is_none() {
                    return Err(UNAVAILABLE);
                }
                let recipient = if send_to_self {
                    Some(
                        email
                            .as_deref()
                            .filter(|v| request::valid_email(v))
                            .ok_or((StatusCode::BAD_REQUEST, "confirmed_email_required"))?,
                    )
                } else {
                    None
                };
                (
                    PortalRequest::parse(
                        "/rest/v1/rpc/queue_mail_connection_test",
                        json!({"p_protocol":protocol}).to_string().as_bytes(),
                    ),
                    recipient,
                )
            }
        };
        let result = query
            .ok_or(UNAVAILABLE)?
            .execute(reader, session)
            .await
            .map_err(|e| {
                if matches!(e, ReadError::Denied) {
                    DENIED
                } else {
                    UNAVAILABLE
                }
            })?;
        if method == Method::GET {
            if !serde_json::from_slice::<Value>(&result).is_ok_and(|v| v.is_object()) {
                return Err(DENIED);
            }
            return Ok(
                json!({"relay_configured":self.relay.is_some(),"invitations_enabled":self.invitations}),
            );
        }
        let ticket: String = serde_json::from_slice(&result).map_err(|_| UNAVAILABLE)?;
        self.relay
            .as_ref()
            .ok_or(UNAVAILABLE)?
            .execute(&ticket, recipient)
            .await
            .map_err(|_| UNAVAILABLE)
    }
}
