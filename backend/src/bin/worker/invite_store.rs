//! Narrow invite HTTP bridge. User-authorized reservations go through the
//! existing same-origin REST routes; completion uses signed identity IPC.
use reqwest::{Client, Url, header::HeaderValue};
use serde_json::Value;
use std::path::Path;
use zeroize::Zeroizing;
const MAX_HTTP_RESPONSE: usize = 1024 * 1024;
pub(super) struct InviteStore {
    origin: String,
    permissions: Url,
    reservation: Url,
    client: Client,
    identity_key: Zeroizing<String>,
}

impl InviteStore {
    pub(super) fn load() -> Result<Self, &'static str> {
        const INVALID: &str = "invalid invite configuration";
        let origin = std::env::var("LUMINOVIA_INVITE_ORIGIN")
            .map_err(|_| "invite configuration unavailable")?;
        let (parsed, client) = super::site::connect(&origin)?;
        let mut permissions = parsed.clone();
        permissions.set_path("/backend/rest/v1/rpc/get_my_permissions");
        let mut reservation = parsed.clone();
        reservation.set_path("/backend/rest/v1/rpc/reserve_invitation");
        let key_path = std::env::var_os("LUMINOVIA_INVITE_IDENTITY_KEY_FILE")
            .ok_or("invite IPC key unavailable")?;
        let identity_key = super::invite_auth::private_key(Path::new(&key_path))?;
        if identity_key.len() != 64 || !identity_key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(INVALID);
        }
        Ok(Self {
            origin,
            permissions,
            reservation,
            client,
            identity_key,
        })
    }

    pub(super) fn origin(&self) -> &str {
        &self.origin
    }

    pub(super) async fn permissions(&self, bearer: &str) -> Result<Vec<String>, u16> {
        let value = self
            .post_user(&self.permissions, bearer, &serde_json::json!({}))
            .await?;
        let rows = value.as_array().ok_or(503u16)?;
        if rows.len() > 256 {
            return Err(503);
        }
        rows.iter()
            .map(|value| value.as_str().map(str::to_owned).ok_or(503u16))
            .collect()
    }

    pub(super) async fn reserve(&self, bearer: &str, input: &Value) -> Result<Value, u16> {
        if !input.is_object() {
            return Err(400);
        }
        self.post_user(
            &self.reservation,
            bearer,
            &serde_json::json!({"p_invitation": input}),
        )
        .await
    }

    pub(super) async fn complete(&self, delivered: bool, args: &Value) -> Result<(), u16> {
        #[cfg(target_os = "linux")]
        return luminovia_backend::invoice_repository::identity_worker::finish_lecturer_invitation(
            &self.identity_key,
            delivered,
            args,
        )
        .await
        .map_err(|_| 503u16);
        #[cfg(not(target_os = "linux"))]
        Err(503)
    }
    async fn post_user(&self, url: &Url, bearer: &str, body: &Value) -> Result<Value, u16> {
        if bearer.is_empty()
            || bearer.len() > 16 * 1024
            || bearer
                .bytes()
                .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            || bearer.starts_with("sb_secret_")
        {
            return Err(401);
        }
        let mut authorization =
            HeaderValue::from_str(&format!("Bearer {bearer}")).map_err(|_| 401u16)?;
        authorization.set_sensitive(true);
        let response = self
            .client
            .post(url.clone())
            .header("authorization", authorization)
            .json(body)
            .send()
            .await
            .map_err(|_| 503u16)?;
        if !response.status().is_success() {
            return Err(
                if matches!(response.status().as_u16(), 401 | 403 | 400 | 409 | 429) {
                    response.status().as_u16()
                } else {
                    503
                },
            );
        }
        if response
            .content_length()
            .is_some_and(|size| size > MAX_HTTP_RESPONSE as u64)
        {
            return Err(503);
        }
        let mut response = response;
        let mut bytes = Zeroizing::new(Vec::new());
        while let Some(chunk) = response.chunk().await.map_err(|_| 503u16)? {
            if bytes.len().saturating_add(chunk.len()) > MAX_HTTP_RESPONSE {
                return Err(503);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| 503)
    }
}
