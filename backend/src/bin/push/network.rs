#[path = "../common/outbound.rs"]
mod outbound;
use outbound::public;

use std::time::Duration;

const PROVIDERS: &[&str] = &[
    "fcm.googleapis.com",
    "updates.push.services.mozilla.com",
    "web.push.apple.com",
];

pub fn endpoint(raw: &str) -> Result<reqwest::Url, ()> {
    if raw.len() > 2048 || raw.chars().any(char::is_whitespace) || raw.contains('\\') {
        return Err(());
    }
    let url = reqwest::Url::parse(raw).map_err(|_| ())?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() == "/"
        || !url.host_str().is_some_and(|host| PROVIDERS.contains(&host))
    {
        return Err(());
    }
    Ok(url)
}

fn retry_after(value: Option<&reqwest::header::HeaderValue>) -> Option<u32> {
    let value = value?.to_str().ok()?;
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return Some(value.parse::<u32>().unwrap_or(u32::MAX).min(86_400));
    }
    let date = httpdate::parse_http_date(value).ok()?;
    if httpdate::fmt_http_date(date) != value {
        return None;
    }
    let wait = date
        .duration_since(std::time::SystemTime::now())
        .unwrap_or_default();
    Some(wait.as_secs_f64().ceil().min(86_400.0) as u32)
}

pub async fn transmit(
    url: reqwest::Url,
    authorization: String,
    body: Vec<u8>,
) -> (&'static str, Option<&'static str>, Option<u32>) {
    let Some(host) = url.host_str() else {
        return ("failed", Some("endpoint_or_keys_invalid"), None);
    };
    let addresses = match tokio::time::timeout(
        Duration::from_secs(15),
        tokio::net::lookup_host((host, 443)),
    )
    .await
    {
        Ok(Ok(found)) => found.collect::<Vec<_>>(),
        _ => return ("retry", Some("provider_resolution"), None),
    };
    if addresses.is_empty() {
        return ("retry", Some("provider_resolution"), None);
    }
    // Reject mixed answers as well as private or special-use destinations.
    if addresses.iter().any(|addr| !public(addr.ip())) {
        return ("failed", Some("endpoint_address_blocked"), None);
    }
    let client = match reqwest::Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .resolve(host, addresses[0])
        .build()
    {
        Ok(client) => client,
        Err(_) => return ("retry", Some("provider_connection"), None),
    };
    let response = client
        .post(url)
        .header(reqwest::header::AUTHORIZATION, authorization)
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .header(reqwest::header::CONTENT_ENCODING, "aes128gcm")
        .header("TTL", "300")
        .header("Urgency", "normal")
        .body(body)
        .send()
        .await;
    match response {
        Err(error) if error.is_connect() => ("retry", Some("provider_connection"), None),
        Err(_) => ("uncertain", Some("provider_acceptance_unknown"), None),
        Ok(response) if response.status().is_success() => ("accepted", None, None),
        Ok(response) if response.status().as_u16() == 404 || response.status().as_u16() == 410 => {
            ("gone", Some("subscription_gone"), None)
        }
        Ok(response)
            if response.status().as_u16() == 408
                || response.status().as_u16() == 429
                || response.status().is_server_error() =>
        {
            let limited = response.status().as_u16() == 429;
            let after = retry_after(response.headers().get(reqwest::header::RETRY_AFTER));
            (
                "retry",
                Some(if limited {
                    "provider_rate_limited"
                } else {
                    "provider_rejected"
                }),
                after,
            )
        }
        Ok(_) => ("failed", Some("provider_rejected"), None),
    }
}
