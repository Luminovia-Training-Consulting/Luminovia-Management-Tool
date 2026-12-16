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
use luminovia_backend::invoice_repository::identity_worker::MailCheck;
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
    respond(
        &admin.origin,
        &method,
        &headers,
        &body,
        async |bearer, command| admin.dispatch(&reader, bearer, command).await,
    )
    .await
}

async fn respond(
    allowed: &HeaderValue,
    method: &Method,
    headers: &HeaderMap,
    body: &[u8],
    dispatch: impl AsyncFnOnce(HeaderValue, Command) -> Result<Value, Failure>,
) -> Response {
    let mut origins = headers.get_all(header::ORIGIN).iter();
    let origin = origins.next();
    if origin.is_some_and(|value| value != allowed) || origins.next().is_some() {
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
    let mut response = if *method == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        let result = match admission(method, headers, body) {
            Ok((bearer, command)) => dispatch(bearer, command).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(data) => Json(data).into_response(),
            Err((status, error)) => (status, Json(json!({"error":error}))).into_response(),
        }
    };
    let output = response.headers_mut();
    output.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    output.insert(header::VARY, HeaderValue::from_static("Origin"));
    if let Some(origin) = origin {
        output.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
        if *method == Method::OPTIONS {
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

fn admission(
    method: &Method,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<(HeaderValue, Command), Failure> {
    if !matches!(*method, Method::GET | Method::POST) {
        return Err((StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed"));
    }
    let bearer = super::bearer(headers)
        .filter(|v| v.as_bytes().starts_with(b"Bearer ") && v.as_bytes().len() >= 27)
        .ok_or(UNAUTHORIZED)?;
    let command = request::parse(method, headers, body)
        .ok_or((StatusCode::BAD_REQUEST, "invalid_request"))?;
    Ok((bearer, command))
}

impl Admin {
    async fn dispatch(
        &self,
        reader: &InvoiceRepository,
        bearer: HeaderValue,
        command: Command,
    ) -> Result<Value, Failure> {
        let _permit = self.capacity.try_acquire().map_err(|_| UNAVAILABLE)?;
        let (session, email) = self.auth.session_with_email(bearer).await.map_err(|s| {
            if matches!(s, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                UNAUTHORIZED
            } else {
                UNAVAILABLE
            }
        })?;
        match command {
            Command::Status => {
                reader
                    .authorize_mail_status(session)
                    .await
                    .map_err(database_error)?;
                Ok(status_flags(self.relay.is_some(), self.invitations))
            }
            Command::Check(check) => {
                let relay = self.relay.as_ref().ok_or(UNAVAILABLE)?;
                let recipient = recipient(check, email.as_deref())?;
                let query = PortalRequest::parse(
                    "/rest/v1/rpc/queue_mail_connection_test",
                    match check {
                        MailCheck::Imap => br#"{"p_protocol":"imap"}"#,
                        _ => br#"{"p_protocol":"smtp"}"#,
                    },
                )
                .ok_or(UNAVAILABLE)?;
                let result = query
                    .execute(reader, session)
                    .await
                    .map_err(database_error)?;
                let ticket: &str = serde_json::from_slice(&result).map_err(|_| UNAVAILABLE)?;
                relay
                    .execute(ticket, recipient)
                    .await
                    .map_err(|_| UNAVAILABLE)
            }
        }
    }
}

fn database_error(error: ReadError) -> Failure {
    if matches!(error, ReadError::Denied) {
        DENIED
    } else {
        UNAVAILABLE
    }
}

fn status_flags(relay: bool, invitations: bool) -> Value {
    json!({"relay_configured":relay,"invitations_enabled":invitations})
}

fn recipient(check: MailCheck, confirmed: Option<&str>) -> Result<Option<&str>, Failure> {
    if check != MailCheck::SmtpToSelf {
        return Ok(None);
    }
    confirmed
        .filter(|v| request::valid_email(v))
        .map(Some)
        .ok_or((StatusCode::BAD_REQUEST, "confirmed_email_required"))
}

#[cfg(test)]
mod tests;
