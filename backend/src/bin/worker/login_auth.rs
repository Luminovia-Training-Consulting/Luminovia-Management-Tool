use reqwest::{Client, Url, header::HeaderValue};
use serde::Deserialize;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};

const MAX_RESPONSE: usize = 64 * 1024;

pub(super) struct Auth {
    origin: String,
    endpoint: Url,
    key: HeaderValue,
    client: Client,
}

pub(super) struct Session {
    pub(super) user_id: String,
    pub(super) access_token: String,
    pub(super) refresh_token: String,
    pub(super) expires_in: u64,
}

#[derive(Deserialize)]
struct AuthReply {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    user: User,
}

#[derive(Deserialize)]
struct User {
    id: String,
}

impl Auth {
    pub(super) fn load() -> Result<Self, &'static str> {
        let origin =
            std::env::var("LUMINOVIA_LOGIN_ORIGIN").map_err(|_| "login auth unavailable")?;
        let key = std::env::var("LUMINOVIA_LOGIN_PUBLISHABLE_KEY")
            .map_err(|_| "login auth unavailable")?;
        let url = Url::parse(&origin).map_err(|_| "invalid login auth configuration")?;
        let host = url.host_str().ok_or("invalid login auth configuration")?;
        if url.scheme() != "https"
            || url.origin().ascii_serialization() != origin
            || !host.contains('.')
            || host.parse::<IpAddr>().is_ok()
            || url.port().is_some()
            || url.username() != ""
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !key.starts_with("sb_publishable_")
            || key.len() <= "sb_publishable_".len()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("invalid login auth configuration");
        }
        let key = HeaderValue::from_str(&key).map_err(|_| "invalid login auth configuration")?;
        let mut endpoint = url.clone();
        endpoint.set_path("/backend/auth/v1/token");
        endpoint.set_query(Some("grant_type=password"));
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(true)
            .resolve(host, SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 443))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| "login auth unavailable")?;
        Ok(Self {
            origin,
            endpoint,
            key,
            client,
        })
    }

    pub(super) fn origin(&self) -> &str {
        &self.origin
    }

    pub(super) async fn sign_in(&self, email: &str, password: &str) -> Result<Session, u16> {
        if email.is_empty()
            || email.encode_utf16().count() > 254
            || password.is_empty()
            || password.len() > 4096
            || email.chars().any(char::is_control)
            || password.contains('\0')
        {
            return Err(401);
        }
        let response = self
            .client
            .post(self.endpoint.clone())
            .header("apikey", self.key.clone())
            .json(&serde_json::json!({"email":email,"password":password}))
            .send()
            .await
            .map_err(|_| 503u16)?;
        let status = response.status();
        if !status.is_success() {
            return Err(if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
                429
            } else if matches!(status.as_u16(), 400 | 401 | 403 | 422) {
                401
            } else {
                503
            });
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE as u64)
        {
            return Err(503);
        }
        let mut response = response;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| 503u16)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                return Err(503);
            }
            bytes.extend_from_slice(&chunk);
        }
        let reply: AuthReply = serde_json::from_slice(&bytes).map_err(|_| 503u16)?;
        if reply.user.id.is_empty()
            || reply.user.id.len() > 64
            || reply.access_token.is_empty()
            || reply.access_token.len() > 16 * 1024
            || reply.refresh_token.is_empty()
            || reply.refresh_token.len() > 16 * 1024
            || reply.expires_in == 0
        {
            return Err(503);
        }
        Ok(Session {
            user_id: reply.user.id,
            access_token: reply.access_token,
            refresh_token: reply.refresh_token,
            expires_in: reply.expires_in,
        })
    }
}
