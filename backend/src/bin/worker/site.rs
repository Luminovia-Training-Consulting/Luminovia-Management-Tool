//! Only send credentials over local TLS with the configured site name.
use reqwest::{Client, Url};
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

pub(super) fn origin_url(origin: &str) -> Result<Url, &'static str> {
    let url = Url::parse(origin).map_err(|_| "invalid worker site configuration")?;
    let host = url.host_str().ok_or("invalid worker site configuration")?;
    if url.scheme() != "https"
        || url.origin().ascii_serialization() != origin
        || !host.contains('.')
        || host.parse::<IpAddr>().is_ok()
        || url.port().is_some()
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("invalid worker site");
    }
    Ok(url)
}
pub(super) fn connect(origin: &str) -> Result<(Url, Client), &'static str> {
    let url = origin_url(origin)?;
    let host = url.host_str().ok_or("invalid worker site configuration")?;
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .resolve(host, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443))
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "worker site unavailable")?;
    Ok((url, client))
}

use reqwest::header::HeaderValue;
use serde_json::Value;
const MAX_HTTP_RESPONSE: usize = 1024 * 1024;
const RESERVE_DOCUMENT_TIMEOUT: Duration = Duration::from_secs(42);

fn operation_timeout(operation: &str) -> Option<Duration> {
    (operation == "reserve_document").then_some(RESERVE_DOCUMENT_TIMEOUT)
}

pub(super) async fn post_user(
    client: &Client,
    root: &Url,
    operation: &str,
    bearer: &str,
    body: &Value,
) -> Result<Value, u16> {
    post_bounded(client, root, operation, bearer, body, MAX_HTTP_RESPONSE).await
}

pub(super) async fn post_bounded(
    client: &Client,
    root: &Url,
    operation: &str,
    bearer: &str,
    body: &Value,
    limit: usize,
) -> Result<Value, u16> {
    if !super::http_common::valid_bearer_token(bearer) {
        return Err(401);
    }
    let mut authorization =
        HeaderValue::from_str(&format!("Bearer {bearer}")).map_err(|_| 401u16)?;
    authorization.set_sensitive(true);
    // Callers restrict their own operation sets. Additionally require a
    // compiled Rust handler before constructing a same-origin user request.
    let path = format!("/rest/v1/rpc/{operation}");
    if luminovia_backend::invoice_repository::routes::all()
        .binary_search(&path.as_str())
        .is_err()
    {
        return Err(503);
    }
    let mut url = root.clone();
    url.set_path(&format!("/backend{path}"));
    let payload = serde_json::to_vec(body).map_err(|_| 503u16)?;
    if payload.len() > 16 * 1024 {
        return Err(400);
    }
    let mut request = client
        .post(url)
        .header("authorization", authorization)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(payload);
    if let Some(timeout) = operation_timeout(operation) {
        request = request.timeout(timeout);
    }
    let response = request.send().await.map_err(|_| 503u16)?;
    // Keep the reservation timeout distinct from a generic service outage.
    // Do not forward the upstream response body or change unrelated RPCs.
    if operation == "reserve_document" && response.status().as_u16() == 408 {
        return Err(408);
    }
    if response.status().as_u16() == 409
        && matches!(
            operation,
            "reserve_academy_account" | "academy_reserve_invitation_delivery_retry"
        )
    {
        let bytes = super::response::private_bytes(response, 4096)
            .await
            .map_err(|e| e.status(409))?;
        let limit = serde_json::from_slice::<Value>(&bytes)
            .is_ok_and(|v| v["code"] == "PT409" && v["details"] == "academy_seat_limit");
        // Internal marker only. Academy maps both failures to HTTP 409.
        return Err(if limit { 460 } else { 409 });
    }
    if !response.status().is_success() {
        return Err(
            if matches!(response.status().as_u16(), 401 | 403 | 400 | 409 | 429) {
                response.status().as_u16()
            } else {
                503
            },
        );
    }
    let bytes = super::response::private_bytes(response, limit)
        .await
        .map_err(|_| 503u16)?;
    serde_json::from_slice(&bytes).map_err(|_| 503)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserve_document_uses_42s_per_request_timeout_only() {
        assert_eq!(
            operation_timeout("reserve_document"),
            Some(Duration::from_secs(42))
        );
        assert_eq!(operation_timeout("reserve_academy_account"), None);
        assert_eq!(operation_timeout("other_rpc"), None);
    }
}
