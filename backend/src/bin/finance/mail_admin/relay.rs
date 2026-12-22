use hmac::{Hmac, KeyInit, Mac};
use reqwest::Client;
#[cfg(unix)]
use reqwest::redirect::Policy;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::Sha256;
#[cfg(unix)]
use std::{
    fs::{self, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Duration,
};
use zeroize::Zeroizing;

#[cfg(unix)]
const TOKEN_FILE: &str = "/run/credentials/luminovia-finance.service/mail-control.token";
const ENDPOINT: &str = "http://127.0.0.1:18768/connection-test";
const MAX_RESPONSE: usize = 16 * 1024;
const SAFE_ERRORS: &[&str] = &[
    "connect_failed",
    "tls_failed",
    "authentication_failed",
    "protocol_failed",
    "timeout",
    "configuration_changed",
    "configuration_unavailable",
];

pub(super) struct Relay {
    token: Zeroizing<Vec<u8>>,
    client: Client,
}

impl Relay {
    #[cfg(unix)]
    pub(super) fn load() -> Result<Self, &'static str> {
        // A service-private read-only mount can preserve mode 0400 on hosts
        // where systemd exposes credentials with a group-readable ACL mask.
        let token_file = std::env::var_os("LUMINOVIA_MAIL_CONTROL_TOKEN_FILE");
        let path = token_file
            .as_deref()
            .map_or(Path::new(TOKEN_FILE), Path::new);
        let before = fs::symlink_metadata(path).map_err(|_| "mail relay unavailable")?;
        if !path.is_absolute()
            || !before.file_type().is_file()
            || before.len() > 8193
            || before.permissions().mode() & 0o077 != 0
        {
            return Err("mail relay unavailable");
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .map_err(|_| "mail relay unavailable")?;
        let opened = file.metadata().map_err(|_| "mail relay unavailable")?;
        if opened.len() > 8193
            || opened.permissions().mode() & 0o077 != 0
            || !opened.is_file()
            || opened.dev() != before.dev()
            || opened.ino() != before.ino()
        {
            return Err("mail relay unavailable");
        }
        let mut bytes = Zeroizing::new(Vec::with_capacity(8194));
        file.take(8194)
            .read_to_end(&mut bytes)
            .map_err(|_| "mail relay unavailable")?;
        if bytes.len() > 8193 || bytes.len() as u64 != opened.len() {
            return Err("mail relay unavailable");
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        if !(20..=8192).contains(&bytes.len())
            || !bytes
                .iter()
                .copied()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._~-".contains(&byte))
        {
            return Err("mail relay unavailable");
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| "mail relay unavailable")?;
        Ok(Self {
            token: bytes,
            client,
        })
    }

    // Systemd credential validation is available on Unix only.
    #[cfg(not(unix))]
    pub(super) fn load() -> Result<Self, &'static str> {
        Err("mail relay unavailable")
    }

    pub(super) async fn execute(&self, id: &str, recipient: Option<&str>) -> Result<Value, ()> {
        if id
            .parse::<luminovia_backend::identifiers::UserId>()
            .is_err()
            || recipient.is_some_and(|email| !super::request::valid_email(email))
        {
            return Err(());
        }
        let mut payload = serde_json::Map::new();
        payload.insert("test_id".into(), json!(id));
        if let Some(recipient) = recipient {
            payload.insert("recipient".into(), json!(recipient));
        }
        // A ticket can only be claimed once. Authenticate the exact body
        // without sending a reusable control token over the local port.
        let body = serde_json::to_vec(&payload).map_err(|_| ())?;
        let mut mac = Hmac::<Sha256>::new_from_slice(self.token.as_slice()).map_err(|_| ())?;
        mac.update(b"mail-check-v1\0");
        mac.update(&body);
        let tag = luminovia_backend::hex::encode_lower(&mac.finalize().into_bytes());
        let response = self
            .client
            .post(ENDPOINT)
            .header("X-Mail-Check", &tag)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|_| ())?;
        if !response.status().is_success() {
            return Err(());
        }
        let mut signatures = response.headers().get_all("X-Mail-Result").iter();
        let signature = signatures.next().ok_or(())?.clone();
        if signatures.next().is_some() {
            return Err(());
        }
        let mut response = response;
        if response
            .content_length()
            .is_some_and(|size| size > MAX_RESPONSE as u64)
        {
            return Err(());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
            if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE {
                return Err(());
            }
            bytes.extend_from_slice(&chunk);
        }
        let mut mac = Hmac::<Sha256>::new_from_slice(self.token.as_slice()).map_err(|_| ())?;
        mac.update(b"mail-result-v1\0");
        mac.update(tag.as_bytes());
        mac.update(&bytes);
        let encoded = signature.to_str().map_err(|_| ())?;
        if encoded.len() != 64 || !encoded.is_ascii() {
            return Err(());
        }
        let mut signature = [0u8; 32];
        for (i, byte) in signature.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&encoded[i * 2..i * 2 + 2], 16).map_err(|_| ())?;
        }
        mac.verify_slice(&signature).map_err(|_| ())?;
        safe_reply(&bytes)
    }
}

pub(super) fn safe_reply(bytes: &[u8]) -> Result<Value, ()> {
    let reply: RelayReply = serde_json::from_slice(bytes).map_err(|_| ())?;
    if !matches!(reply.status.as_str(), "succeeded" | "failed") {
        return Err(());
    }
    let error_code = if reply.status == "failed" {
        reply
            .error_code
            .as_deref()
            .filter(|code| SAFE_ERRORS.contains(code))
    } else {
        None
    };
    Ok(json!({"status":reply.status,"error_code":error_code}))
}

#[derive(Deserialize)]
struct RelayReply {
    status: String,
    error_code: Option<String>,
}
