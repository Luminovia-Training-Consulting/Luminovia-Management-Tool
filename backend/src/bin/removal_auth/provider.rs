//! Fixed loopback GoTrue API inside Auth's network namespace. Each request
//! gets a new connection. No DNS, proxies, redirects or automatic retries.
use super::{Result, denied};
use axum::{
    body::Bytes,
    http::{HeaderValue, Method, Request, StatusCode, header},
};
use http_body_util::{BodyExt, Full, Limited};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use luminovia_backend::identifiers::UserId;
use luminovia_backend::removal_identity::fingerprint;
use serde::Deserialize;
use std::{net::Ipv4Addr, time::Duration};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::{net::TcpStream, task::JoinSet, time::timeout};

#[derive(Deserialize)]
struct User<'a> {
    id: &'a str,
    created_at: &'a str,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Code {
    Number(u16),
    Text(String),
}

#[derive(Deserialize)]
struct Failure {
    code: Option<Code>,
    error_code: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

enum Outcome {
    Absent,
    Present,
    Acknowledged,
}

/// Match both the current and legacy Supabase error fields. A generic 404
/// or HTML error from another service cannot establish account absence.
fn missing(data: &[u8]) -> Result<Outcome> {
    let failure: Failure = serde_json::from_slice(data).map_err(|_| denied())?;
    match (failure.code, failure.error_code.as_deref()) {
        (Some(Code::Text(code)), None | Some("user_not_found")) if code == "user_not_found" => {
            Ok(Outcome::Absent)
        }
        (None | Some(Code::Number(404)), Some("user_not_found")) => Ok(Outcome::Absent),
        _ => Err(denied()),
    }
}

/// PostgreSQL stores timestamps at microsecond precision. Compare exact
/// integer epoch microseconds to the digest included in the reviewed plan.
fn verify_user(body: &[u8], target: UserId, expected: &str) -> Result<Outcome> {
    let user: User<'_> = serde_json::from_slice(body).map_err(|_| denied())?;
    let timestamp = OffsetDateTime::parse(user.created_at, &Rfc3339).map_err(|_| denied())?;
    let nanos = timestamp.unix_timestamp_nanos();
    if user.id != target.to_string() || nanos % 1000 != 0 {
        return Err(denied());
    }
    let micros = i64::try_from(nanos / 1000).map_err(|_| denied())?;
    if fingerprint(user.id, micros) != expected {
        return Err(denied());
    }
    Ok(Outcome::Present)
}

/// A typed ID is the only variable part of the origin-form request target.
/// Dropping the local JoinSet cancels the HTTP driver on timeout or disconnect.
async fn exchange(
    token: &HeaderValue,
    target: UserId,
    expected: &str,
    delete: bool,
) -> Result<Outcome> {
    let body = if delete {
        Bytes::from_static(br#"{"should_soft_delete":false}"#)
    } else {
        Bytes::new()
    };
    let request = Request::builder()
        .method(if delete { Method::DELETE } else { Method::GET })
        .uri(format!("/admin/users/{target}"))
        .header(header::HOST, "127.0.0.1:9999")
        .header(header::AUTHORIZATION, token.clone())
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-supabase-api-version", "2024-01-01")
        .header(header::CONNECTION, "close")
        .body(Full::new(body))
        .map_err(|_| denied())?;
    let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, 9999)).await?;
    let (mut sender, connection) = http1::handshake(TokioIo::new(socket))
        .await
        .map_err(|_| denied())?;
    let mut driver = JoinSet::new();
    driver.spawn(connection);
    let response = sender.send_request(request).await.map_err(|_| denied())?;
    let status = response.status();
    let json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
    let body = Limited::new(response.into_body(), 256 * 1024)
        .collect()
        .await
        .map_err(|_| denied())?
        .to_bytes();
    match status {
        StatusCode::NOT_FOUND if json => missing(&body),
        StatusCode::OK | StatusCode::NO_CONTENT if delete && body.is_empty() => {
            Ok(Outcome::Acknowledged)
        }
        StatusCode::OK if json && delete && serde_json::from_slice::<Empty>(&body).is_ok() => {
            Ok(Outcome::Acknowledged)
        }
        StatusCode::OK if json => verify_user(&body, target, expected),
        _ => Err(denied()),
    }
}

async fn call(
    token: &HeaderValue,
    target: UserId,
    expected: &str,
    delete: bool,
) -> Result<Outcome> {
    timeout(
        Duration::from_secs(2),
        exchange(token, target, expected, delete),
    )
    .await
    .map_err(|_| denied())?
}

/// The nil UUID is reserved for a non-mutating check of the admin credential.
pub(super) async fn health(token: &HeaderValue) -> Result<()> {
    if !matches!(
        call(token, UserId::from_bytes([0; 16]), "", false).await?,
        Outcome::Absent
    ) {
        return Err(denied());
    }
    Ok(())
}

/// An unexpected identity incarnation always fails the operation.
pub(super) async fn present(token: &HeaderValue, target: UserId, expected: &str) -> Result<bool> {
    match call(token, target, expected, false).await? {
        Outcome::Absent => Ok(false),
        Outcome::Present => Ok(true),
        Outcome::Acknowledged => Err(denied()),
    }
}

/// An empty DELETE acknowledgement is valid but never proves absence. Require
/// a fresh authenticated GET before signing any successful removal response.
pub(super) async fn remove(token: &HeaderValue, target: UserId, expected: &str) -> Result<()> {
    call(token, target, expected, true).await?;
    if present(token, target, expected).await? {
        return Err(denied());
    }
    Ok(())
}
