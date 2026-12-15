//! Fixed-endpoint Auth invitation delivery. This client owns only the
//! service-role credential used after a caller-scoped reservation succeeds.
use luminovia_backend::invoice_repository::identity_worker::definite_rejection;
use reqwest::{Client, Url, header::HeaderValue};
use serde::Deserialize;
use std::{
    env,
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
use zeroize::Zeroizing;

const CONFIG: &str = "invalid invite Auth configuration";
const MAX_KEY: u64 = 16 * 1024;
const MAX_REPLY: usize = 64 * 1024;

pub(super) struct InviteAuth {
    endpoint: Url,
    key: HeaderValue,
    client: Client,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InviteError {
    /// Auth explicitly declined this recipient and will not have sent an email.
    Rejected,
    /// Delivery outcome is ambiguous or the upstream response was unusable.
    Uncertain,
}

#[derive(Deserialize)]
struct User {
    id: String,
}

#[derive(Deserialize)]
struct AuthError {
    error_code: Option<String>,
    code: Option<serde_json::Value>,
}

impl InviteAuth {
    pub(super) fn load() -> Result<Self, &'static str> {
        let origin = env::var("LUMINOVIA_INVITE_ORIGIN").map_err(|_| CONFIG)?;
        let (mut endpoint, client) = super::site::connect(&origin)?;
        let path = env::var_os("LUMINOVIA_INVITE_SERVICE_ROLE_KEY_FILE").ok_or(CONFIG)?;
        let key = private_key(Path::new(&path))?;
        endpoint.set_path("/backend/auth/v1/invite");
        endpoint
            .query_pairs_mut()
            .append_pair("redirect_to", &format!("{origin}/auth/callback"));
        let mut key = HeaderValue::from_str(key.as_str()).map_err(|_| CONFIG)?;
        key.set_sensitive(true);
        Ok(Self {
            endpoint,
            key,
            client,
        })
    }

    pub(super) async fn invite(&self, email: &str) -> Result<String, InviteError> {
        if !valid_email(email) {
            return Err(InviteError::Uncertain);
        }
        let response = self
            .client
            .post(self.endpoint.clone())
            .header("apikey", self.key.clone())
            .header(
                reqwest::header::AUTHORIZATION,
                bearer(&self.key).map_err(|_| InviteError::Uncertain)?,
            )
            .json(&serde_json::json!({"email":email}))
            .send()
            .await
            .map_err(|_| InviteError::Uncertain)?;
        let status = response.status();
        let bytes = bounded_body(response).await?;
        if !status.is_success() {
            let error: AuthError =
                serde_json::from_slice(&bytes).map_err(|_| InviteError::Uncertain)?;
            let rejected = definite_rejection(
                Some(f64::from(status.as_u16())),
                error
                    .error_code
                    .as_deref()
                    .or_else(|| error.code.as_ref().and_then(serde_json::Value::as_str)),
            );
            return Err(if rejected {
                InviteError::Rejected
            } else {
                InviteError::Uncertain
            });
        }
        let user: User = serde_json::from_slice(&bytes).map_err(|_| InviteError::Uncertain)?;
        if !uuid(&user.id) {
            return Err(InviteError::Uncertain);
        }
        Ok(user.id.to_ascii_lowercase())
    }
}

pub(super) fn private_key(path: &Path) -> Result<Zeroizing<String>, &'static str> {
    if !path.is_absolute() {
        return Err(CONFIG);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| CONFIG)?;
    let metadata = file.metadata().map_err(|_| CONFIG)?;
    if !metadata.is_file()
        || metadata.permissions().mode() & 0o077 != 0
        || metadata.len() == 0
        || metadata.len() > MAX_KEY + 2
    {
        return Err(CONFIG);
    }
    let before = metadata;
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.take(MAX_KEY + 3)
        .read_to_end(&mut bytes)
        .map_err(|_| CONFIG)?;
    let after = std::fs::metadata(path).map_err(|_| CONFIG)?;
    if bytes.len() as u64 != before.len()
        || before.dev() != after.dev()
        || before.ino() != after.ino()
    {
        return Err(CONFIG);
    }
    let mut value = Zeroizing::new(String::from_utf8(bytes).map_err(|_| CONFIG)?);
    let trimmed = value.trim_end_matches(['\n', '\r']).len();
    value.truncate(trimmed);
    if value.is_empty()
        || value.len() > MAX_KEY as usize
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return Err(CONFIG);
    }
    Ok(value)
}

fn bearer(key: &HeaderValue) -> Result<HeaderValue, ()> {
    let mut value = HeaderValue::from_bytes(&[b"Bearer ".as_slice(), key.as_bytes()].concat())
        .map_err(|_| ())?;
    value.set_sensitive(true);
    Ok(value)
}

async fn bounded_body(mut response: reqwest::Response) -> Result<Vec<u8>, InviteError> {
    if response
        .content_length()
        .is_some_and(|size| size > MAX_REPLY as u64)
    {
        return Err(InviteError::Uncertain);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| InviteError::Uncertain)? {
        if bytes.len().saturating_add(chunk.len()) > MAX_REPLY {
            return Err(InviteError::Uncertain);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn valid_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.contains('@')
        && domain
            .match_indices('.')
            .any(|(index, _)| index > 0 && index + 1 < domain.len())
        && email.chars().count() <= 254
        && !email
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

pub(super) fn uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}
