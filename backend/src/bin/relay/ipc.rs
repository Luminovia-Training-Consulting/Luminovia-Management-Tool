use super::{Failure, Outcome};
#[path = "../common/mail_delivery.rs"]
mod mail_delivery;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::Sha256;
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    time::{Duration, timeout},
};
use zeroize::Zeroizing;

const PATH: &str = "/run/luminovia-mail/mail.sock";
const LIMIT: usize = 16_384;
type H = Hmac<Sha256>;

fn key() -> Outcome<Zeroizing<Vec<u8>>> {
    let path = std::env::var_os("LUMINOVIA_MAIL_WORKER_KEY_FILE").ok_or(Failure::Config)?;
    let path = Path::new(&path);
    if !path.is_absolute() {
        return Err(Failure::Config);
    }
    let before = std::fs::symlink_metadata(path).map_err(|_| Failure::Config)?;
    if !before.is_file()
        || before.permissions().mode() & 0o077 != 0
        || before.nlink() != 1
        || !(64..=65).contains(&before.len())
    {
        return Err(Failure::Config);
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| Failure::Config)?;
    let meta = f.metadata().map_err(|_| Failure::Config)?;
    if !meta.is_file()
        || meta.dev() != before.dev()
        || meta.ino() != before.ino()
        || meta.len() != before.len()
    {
        return Err(Failure::Config);
    }
    let mut b = Zeroizing::new(Vec::new());
    f.take(66)
        .read_to_end(&mut b)
        .map_err(|_| Failure::Config)?;
    if b.len() as u64 != meta.len() {
        return Err(Failure::Config);
    }
    let after = std::fs::symlink_metadata(path).map_err(|_| Failure::Config)?;
    if after.dev() != meta.dev()
        || after.ino() != meta.ino()
        || after.len() != meta.len()
        || after.nlink() != 1
        || after.ctime() != meta.ctime()
        || after.ctime_nsec() != meta.ctime_nsec()
        || after.permissions().mode() & 0o077 != 0
    {
        return Err(Failure::Config);
    }
    if b.last() == Some(&b'\n') {
        b.pop();
    }
    if b.len() != 64 || !b.iter().all(u8::is_ascii_hexdigit) {
        return Err(Failure::Config);
    }
    Ok(b)
}
// Managed host relays predating the UID pin still authenticate both
// directions by HMAC. Academy mounts require the separate peer identity.
fn expected_peer() -> Outcome<Option<u32>> {
    if std::env::var_os("LUMINOVIA_MAIL_WORKER_UID").is_some()
        || std::env::var("PORTAL_MAIL_RELAY_ACADEMY_NOTIFICATIONS").as_deref() == Ok("true")
    {
        return mail_delivery::worker_uid()
            .map(Some)
            .map_err(|_| Failure::Config);
    }
    Ok(None)
}
pub(super) fn validate() -> Outcome<()> {
    expected_peer()?;
    if std::env::var("PORTAL_RUST_MAIL_WORKER").as_deref() != Ok("1")
        || !std::env::var("PORTAL_MAIL_RELAY_SERVICE_KEY")
            .unwrap_or_default()
            .is_empty()
        || !matches!(
            std::env::var("PORTAL_RUST_MAIL_ADMIN_INGRESS")
                .unwrap_or_else(|_| "0".into())
                .as_str(),
            "0" | "1"
        )
    {
        return Err(Failure::Config);
    }
    key().map(|_| ())
}

pub(super) async fn call(name: &str, args: Value) -> Outcome<Value> {
    if !matches!(
        name,
        "get_mail_delivery_transport"
            | "claim_mail_connection_test"
            | "complete_mail_connection_test"
            | "authorize_academy_notification_email"
            | "record_auth_mail_activity"
            | "mail_worker_health"
    ) {
        return Err(Failure::Config);
    }
    let mut payload = name.as_bytes().to_vec();
    payload.push(0);
    payload.extend(serde_json::to_vec(&args).map_err(|_| Failure::Protocol)?);
    if payload.len() > 8192 {
        return Err(Failure::Protocol);
    }
    let key = key()?;
    timeout(Duration::from_secs(10), async move {
        let mut s = UnixStream::connect(PATH)
            .await
            .map_err(|_| Failure::Connect)?;
        if let Some(expected) = expected_peer()? {
            let peer = s.peer_cred().map_err(|_| Failure::Connect)?;
            if peer.uid() != expected {
                return Err(Failure::Config);
            }
        }
        let mut challenge = [0u8; 32];
        s.read_exact(&mut challenge)
            .await
            .map_err(|_| Failure::Protocol)?;
        let mut mac = H::new_from_slice(&key).map_err(|_| Failure::Config)?;
        mac.update(b"\x01mail");
        mac.update(&challenge);
        mac.update(&payload);
        let tag = mac.finalize().into_bytes();
        let mut frame = Vec::with_capacity(4 + 32 + payload.len());
        frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        frame.extend_from_slice(&tag);
        frame.extend_from_slice(&payload);
        s.write_all(&frame).await.map_err(|_| Failure::Protocol)?;
        let mut size = [0u8; 4];
        s.read_exact(&mut size)
            .await
            .map_err(|_| Failure::Protocol)?;
        let n = u32::from_be_bytes(size) as usize;
        if !(1..=LIMIT).contains(&n) {
            return Err(Failure::Protocol);
        }
        let mut signature = [0u8; 32];
        s.read_exact(&mut signature)
            .await
            .map_err(|_| Failure::Protocol)?;
        let mut reply = vec![0; n];
        s.read_exact(&mut reply)
            .await
            .map_err(|_| Failure::Protocol)?;
        let mut mac = H::new_from_slice(&key).map_err(|_| Failure::Config)?;
        mac.update(b"\x02mail");
        mac.update(&challenge);
        mac.update(&reply);
        mac.verify_slice(&signature)
            .map_err(|_| Failure::Protocol)?;
        let value: Value = serde_json::from_slice(&reply).map_err(|_| Failure::Protocol)?;
        if value.as_object().is_none_or(|o| {
            o.len() != 2 || !o.contains_key("data") || o.get("error") != Some(&Value::Null)
        }) {
            return Err(Failure::Protocol);
        }
        Ok(value["data"].clone())
    })
    .await
    .map_err(|_| Failure::Timeout)?
}
