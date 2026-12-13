//! Read only the dashboard projection. Never forward cookies, client-supplied
//! API keys, URL parameters, role headers or an arbitrary request body.
use std::{net::IpAddr, time::Duration};

use reqwest::{
    Client, StatusCode, Url,
    header::{AUTHORIZATION, HeaderValue},
    redirect::Policy,
};

const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct DashboardRepository {
    client: Client,
    endpoint: Url,
    key: HeaderValue,
}

fn endpoint(base: &str) -> Option<Url> {
    let (scheme, suffix) = base.split_once("://")?;
    let authority = suffix.strip_suffix('/').unwrap_or(suffix);
    if authority.is_empty()
        || authority.contains(['@', '/', '?', '#', '\\'])
        || authority
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return None;
    }
    let mut url = Url::parse(base).ok()?;
    match scheme {
        "https" => {}
        "http" => {
            let host = authority.parse::<axum::http::uri::Authority>().ok()?;
            let ip = host
                .host()
                .trim_matches(['[', ']'])
                .parse::<IpAddr>()
                .ok()?;
            if !ip.is_loopback()
                || url
                    .host_str()?
                    .trim_matches(['[', ']'])
                    .parse::<IpAddr>()
                    .ok()?
                    != ip
            {
                return None;
            }
        }
        _ => return None,
    }
    url.set_path(super::ROUTE);
    Some(url)
}

impl DashboardRepository {
    pub(super) fn new(base: &str, key: &str) -> Option<Self> {
        let endpoint = endpoint(base)?;
        let suffix = key.strip_prefix("sb_publishable_")?;
        if suffix.is_empty()
            || !suffix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return None;
        }
        let mut key = HeaderValue::from_str(key).ok()?;
        key.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(4))
            .build()
            .ok()?;
        Some(Self {
            client,
            endpoint,
            key,
        })
    }

    pub(super) async fn inputs(&self, authorization: HeaderValue) -> Result<Vec<u8>, StatusCode> {
        let mut response = self
            .client
            .post(self.endpoint.clone())
            .header("apikey", self.key.clone())
            .header(AUTHORIZATION, authorization)
            .json(&serde_json::json!({"p_projection":"inputs"}))
            .send()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        match response.status() {
            StatusCode::OK => {}
            status @ (StatusCode::UNAUTHORIZED
            | StatusCode::FORBIDDEN
            | StatusCode::TOO_MANY_REQUESTS) => return Err(status),
            _ => return Err(StatusCode::BAD_GATEWAY),
        }
        let mut input = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?
        {
            if chunk.len() > MAX_INPUT_BYTES - input.len() {
                return Err(StatusCode::BAD_GATEWAY);
            }
            input.extend_from_slice(&chunk);
        }
        Ok(input)
    }
}
