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
    public: Option<HeaderValue>,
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
    pub(super) fn load(accounts: bool) -> Result<Self, &'static str> {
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
        let public = if accounts {
            let value = env::var("LUMINOVIA_INVITE_PUBLISHABLE_KEY").map_err(|_| CONFIG)?;
            let raw = value.strip_prefix("sb_publishable_").ok_or(CONFIG)?;
            if raw.is_empty()
                || !raw
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            {
                return Err(CONFIG);
            }
            Some(HeaderValue::from_str(&value).map_err(|_| CONFIG)?)
        } else {
            None
        };
        Ok(Self {
            endpoint,
            public,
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

impl InviteAuth {
    fn endpoint_for(&self, path: &str) -> Url {
        let mut url = self.endpoint.clone();
        url.set_query(None);
        url.set_path(path);
        url
    }

    pub(super) async fn verify(&self, token: &str) -> bool {
        let Some(public) = &self.public else {
            return false;
        };
        let Ok(response) = self
            .client
            .get(self.endpoint_for("/backend/auth/v1/user"))
            .header("apikey", public.clone())
            .bearer_auth(token)
            .send()
            .await
        else {
            return false;
        };
        if !response.status().is_success() {
            return false;
        }
        bounded_body(response)
            .await
            .ok()
            .and_then(|b| serde_json::from_slice::<User>(&b).ok())
            .is_some_and(|user| uuid(&user.id))
    }

    pub(super) async fn create(&self, email: &str, password: &str) -> Result<String, ()> {
        if self.public.is_none() || !valid_email(email) {
            return Err(());
        }
        #[derive(serde::Serialize)]
        struct Creation<'a> {
            email: &'a str,
            password: &'a str,
            email_confirm: bool,
            app_metadata: serde_json::Value,
        }
        let response = self
            .client
            .post(self.endpoint_for("/backend/auth/v1/admin/users"))
            .header("apikey", self.key.clone())
            .header(reqwest::header::AUTHORIZATION, bearer(&self.key)?)
            .json(&Creation {
                email,
                password,
                email_confirm: true,
                app_metadata: serde_json::json!({"portal_temporary_password":true}),
            })
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() {
            return Err(());
        }
        let bytes = bounded_body(response).await.map_err(|_| ())?;
        let user: User = serde_json::from_slice(&bytes).map_err(|_| ())?;
        uuid(&user.id)
            .then(|| user.id.to_ascii_lowercase())
            .ok_or(())
    }

    pub(super) async fn remove(&self, id: &str) -> Result<(), ()> {
        if self.public.is_none() || !uuid(id) {
            return Err(());
        }
        let response = self
            .client
            .delete(self.endpoint_for(&format!("/backend/auth/v1/admin/users/{id}")))
            .header("apikey", self.key.clone())
            .header(reqwest::header::AUTHORIZATION, bearer(&self.key)?)
            .json(&serde_json::json!({"should_soft_delete":false}))
            .send()
            .await
            .map_err(|_| ())?;
        response.status().is_success().then_some(()).ok_or(())
    }

    pub(super) async fn access_mail(&self, email: &str) -> bool {
        let Some(public) = &self.public else {
            return false;
        };
        if !valid_email(email) {
            return false;
        }
        let mut url = self.endpoint_for("/backend/auth/v1/recover");
        let target = format!(
            "{}/auth/callback?setup=1",
            url.origin().ascii_serialization()
        );
        url.query_pairs_mut().append_pair("redirect_to", &target);
        self.client
            .post(url)
            .header("apikey", public.clone())
            .json(&serde_json::json!({"email":email}))
            .send()
            .await
            .is_ok_and(|r| r.status().is_success())
    }
}
