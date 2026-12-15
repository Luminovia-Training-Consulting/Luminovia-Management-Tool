//! Narrow invite HTTP bridge. User-authorized reservations go through the
//! existing same-origin REST routes; completion uses signed identity IPC.
use reqwest::{Client, Url};
use serde_json::Value;
use std::path::Path;
use zeroize::Zeroizing;

const MAX_RPC_REQUEST: usize = 16 * 1024;
const RPC_NAMES: &[&str] = &[
    "account_me",
    "reserve_account_creation",
    "reserve_participant_account_creation",
    "portal_access",
    "reserve_account_invitation",
    "reserve_invitation_delivery_retry",
    "reserve_company_participant_invitation",
    "reserve_class_participant_invitation",
    "reserve_academy_account",
    "academy_reserve_invitation_delivery_retry",
];

pub(super) struct InviteStore {
    origin: String,
    permissions: Url,
    reservation: Url,
    rpc: Url,
    client: Client,
    identity_key: Zeroizing<String>,
    entry_key: Option<Zeroizing<String>>,
}

impl InviteStore {
    pub(super) fn load(create: bool) -> Result<Self, &'static str> {
        const INVALID: &str = "invalid invite configuration";
        let origin = std::env::var("LUMINOVIA_INVITE_ORIGIN")
            .map_err(|_| "invite configuration unavailable")?;
        let (parsed, client) = super::site::connect(&origin)?;
        let mut permissions = parsed.clone();
        permissions.set_path("/backend/rest/v1/rpc/get_my_permissions");
        let mut reservation = parsed.clone();
        reservation.set_path("/backend/rest/v1/rpc/reserve_invitation");
        let rpc = parsed.clone();
        let key_path = std::env::var_os("LUMINOVIA_INVITE_IDENTITY_KEY_FILE")
            .ok_or("invite IPC key unavailable")?;
        let identity_key = super::invite_auth::private_key(Path::new(&key_path))?;
        if identity_key.len() != 64 || !identity_key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(INVALID);
        }
        let entry_key = if create {
            let path = std::env::var_os("LUMINOVIA_INVITE_ENTRY_KEY_FILE").ok_or(INVALID)?;
            let key = super::invite_auth::private_key(Path::new(&path))?;
            if key.len() != 64
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
                || key.as_str() == identity_key.as_str()
            {
                return Err(INVALID);
            }
            Some(key)
        } else {
            None
        };
        Ok(Self {
            entry_key,
            origin,
            permissions,
            reservation,
            rpc,
            client,
            identity_key,
        })
    }

    pub(super) fn creation_enabled(&self) -> bool {
        self.entry_key.is_some()
    }

    pub(super) async fn record_mail(&self, creation_id: &str, requested: bool) -> Result<(), u16> {
        #[cfg(target_os = "linux")]
        return luminovia_backend::invoice_repository::entry_worker::record_creation_mail(
            self.entry_key.as_ref().ok_or(503u16)?,
            creation_id,
            requested,
        )
        .await
        .map_err(|_| 503u16);
        #[cfg(not(target_os = "linux"))]
        Err(503)
    }

    pub(super) fn origin(&self) -> &str {
        &self.origin
    }

    pub(super) async fn permissions(&self, bearer: &str) -> Result<Vec<String>, u16> {
        let value = super::site::post_user(
            &self.client,
            &self.permissions,
            bearer,
            &serde_json::json!({}),
        )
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
        super::site::post_user(
            &self.client,
            &self.reservation,
            bearer,
            &serde_json::json!({"p_invitation": input}),
        )
        .await
    }

    /// Caller-scoped operations for account invitation flows only.
    pub(super) async fn rpc(&self, token: &str, name: &str, args: &Value) -> Result<Value, u16> {
        if !RPC_NAMES.contains(&name) || !args.is_object() {
            return Err(400);
        }
        let body = serde_json::to_vec(args).map_err(|_| 503u16)?;
        if body.len() > MAX_RPC_REQUEST {
            return Err(400);
        }
        let mut endpoint = self.rpc.clone();
        endpoint.set_path(&format!("/backend/rest/v1/rpc/{name}"));
        super::site::post_user(&self.client, &endpoint, token, args).await
    }

    /// Fixed identity-worker operations. No arbitrary RPC name or worker path
    /// can be supplied by an account request.
    pub(super) async fn identity(&self, name: &'static str, args: &Value) -> Result<Value, u16> {
        #[cfg(target_os = "linux")]
        {
            luminovia_backend::invoice_repository::identity_worker::accounts_invitation_operation(
                &self.identity_key,
                name,
                args,
            )
            .await
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (name, args);
            Err(503)
        }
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
}
