//! Validate the operator's private mounts and reject accidental substitution
//! of a general service JWT. Only GoTrue has the key to verify the signature.
use super::{Result, UID, denied, now};
use axum::http::HeaderValue;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Deserialize;
use std::{
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};
use zeroize::Zeroizing;

/// Open before checking metadata. Do not follow links or block on a FIFO.
pub(super) fn read(path: &str, limit: usize) -> Result<Zeroizing<Vec<u8>>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.uid() != UID
        || meta.nlink() != 1
        || meta.mode() & 0o7777 != 0o600
        || !(1..=limit as u64 + 1).contains(&meta.len())
    {
        return Err(denied());
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(limit + 2));
    file.take(limit as u64 + 2).read_to_end(&mut bytes)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.is_empty() || bytes.len() > limit {
        return Err(denied());
    }
    Ok(bytes)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Header<'a> {
    alg: &'a str,
    typ: &'a str,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Claims<'a> {
    role: &'a str,
    aud: &'a str,
    installation_id: &'a str,
    iat: u64,
    exp: u64,
    #[serde(default)]
    nbf: u64,
    #[serde(rename = "iss", default)]
    _issuer: &'a str,
}

fn segment(value: Option<&str>) -> Result<Zeroizing<Vec<u8>>> {
    let bytes = URL_SAFE_NO_PAD
        .decode(value.ok_or_else(denied)?)
        .map_err(|_| denied())?;
    Ok(Zeroizing::new(bytes))
}

/// Check the exact claims and lifetime on each exchange. There is no
/// service-role fallback, signing secret, user subject or impersonation path.
pub(super) fn bearer(installation: &str) -> Result<HeaderValue> {
    let raw = read("/run/credentials/auth.jwt", 16 * 1024)?;
    let token = std::str::from_utf8(&raw).map_err(|_| denied())?;
    let mut parts = token.split('.');
    let header = segment(parts.next())?;
    let payload = segment(parts.next())?;
    if segment(parts.next())?.len() != 32 || parts.next().is_some() {
        return Err(denied());
    }
    let header: Header<'_> = serde_json::from_slice(&header).map_err(|_| denied())?;
    let claims: Claims<'_> = serde_json::from_slice(&payload).map_err(|_| denied())?;
    let clock = now()?;
    if header.alg != "HS256"
        || header.typ != "JWT"
        || claims.role != "luminovia_removal_auth"
        || claims.aud != "authenticated"
        || claims.installation_id != installation
        || claims.iat == 0
        || claims.iat > clock
        || claims.nbf > clock
        || claims.exp <= clock + 10
        || claims.exp > claims.iat + 86_400
    {
        return Err(denied());
    }
    let value = Zeroizing::new(format!("Bearer {token}"));
    let mut bearer = HeaderValue::from_bytes(value.as_bytes()).map_err(|_| denied())?;
    bearer.set_sensitive(true);
    Ok(bearer)
}
