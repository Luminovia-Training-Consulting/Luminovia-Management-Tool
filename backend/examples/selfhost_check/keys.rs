use super::Env;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier};
use reqwest::Url;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

fn value<'a>(env: &'a Env, key: &str) -> Result<&'a str, &'static str> {
    env.get(key)
        .map(String::as_str)
        .ok_or("missing selfhost setting")
}

fn jwt_parts(token: &str) -> Result<(&str, &str, &str), &'static str> {
    let mut parts = token.split('.');
    let header = parts.next().ok_or("invalid selfhost token")?;
    let payload = parts.next().ok_or("invalid selfhost token")?;
    let signature = parts.next().ok_or("invalid selfhost token")?;
    if parts.next().is_some() || header.is_empty() || payload.is_empty() || signature.is_empty() {
        return Err("invalid selfhost token");
    }
    Ok((header, payload, signature))
}

fn json_segment(segment: &str) -> Result<serde_json::Value, &'static str> {
    let bytes = URL_SAFE_NO_PAD
        .decode(segment)
        .map_err(|_| "invalid selfhost token")?;
    serde_json::from_slice(&bytes).map_err(|_| "invalid selfhost token")
}

fn role_token(token: &str, role: &str, secret: &[u8]) -> Result<(), &'static str> {
    let (header, payload, signature) = jwt_parts(token)?;
    if json_segment(header)?["alg"] != "HS256" || json_segment(payload)?["role"] != role {
        return Err("invalid selfhost token");
    }
    let mut mac = HmacSha256::new_from_slice(secret).map_err(|_| "invalid selfhost token")?;
    mac.update(format!("{header}.{payload}").as_bytes());
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| "invalid selfhost token")?;
    mac.verify_slice(&signature)
        .map_err(|_| "invalid selfhost token")
}

fn asymmetric_role_token(
    token: &str,
    role: &str,
    key: &VerifyingKey,
    kid: &str,
) -> Result<(), &'static str> {
    let (header, payload, signature) = jwt_parts(token)?;
    let metadata = json_segment(header)?;
    if metadata["alg"] != "ES256"
        || metadata["kid"] != kid
        || json_segment(payload)?["role"] != role
    {
        return Err("invalid selfhost token");
    }
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| "invalid selfhost token")?;
    let signature =
        Signature::from_slice(&signature_bytes).map_err(|_| "invalid selfhost token")?;
    key.verify(format!("{header}.{payload}").as_bytes(), &signature)
        .map_err(|_| "invalid selfhost token")
}

pub(super) fn check(server: &Env, public: &Env) -> Result<(), &'static str> {
    let secret = value(server, "JWT_SECRET")?;
    for (name, role) in [("ANON_KEY", "anon"), ("SERVICE_ROLE_KEY", "service_role")] {
        role_token(value(server, name)?, role, secret.as_bytes())?;
    }

    let jwks: serde_json::Value =
        serde_json::from_str(value(server, "JWT_JWKS")?).map_err(|_| "invalid selfhost key set")?;
    let private_keys: serde_json::Value =
        serde_json::from_str(value(server, "JWT_KEYS")?).map_err(|_| "invalid selfhost key set")?;
    let keys = jwks["keys"].as_array().ok_or("invalid selfhost key set")?;
    let private = private_keys.as_array().ok_or("invalid selfhost key set")?;
    let ec = keys.first().ok_or("invalid selfhost key set")?;
    let kid = ec["kid"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("invalid selfhost key id")?;
    let oct = keys.get(1).ok_or("invalid selfhost key set")?;
    if URL_SAFE_NO_PAD
        .decode(oct["k"].as_str().ok_or("invalid selfhost key set")?)
        .map_err(|_| "invalid selfhost key set")?
        != secret.as_bytes()
        || ec["kty"] != "EC"
        || ec["crv"] != "P-256"
        || ec.get("d").is_some()
        || private.first().and_then(|v| v.get("kid")) != ec.get("kid")
    {
        return Err("invalid selfhost key set");
    }
    let x = URL_SAFE_NO_PAD
        .decode(ec["x"].as_str().ok_or("invalid selfhost key set")?)
        .map_err(|_| "invalid selfhost key set")?;
    let y = URL_SAFE_NO_PAD
        .decode(ec["y"].as_str().ok_or("invalid selfhost key set")?)
        .map_err(|_| "invalid selfhost key set")?;
    if x.len() != 32 || y.len() != 32 {
        return Err("invalid selfhost key set");
    }
    let mut point = Vec::with_capacity(65);
    point.push(4);
    point.extend_from_slice(&x);
    point.extend_from_slice(&y);
    let verifying_key =
        VerifyingKey::from_sec1_bytes(&point).map_err(|_| "invalid selfhost key set")?;
    for (name, role) in [
        ("ANON_KEY_ASYMMETRIC", "anon"),
        ("SERVICE_ROLE_KEY_ASYMMETRIC", "service_role"),
    ] {
        asymmetric_role_token(value(server, name)?, role, &verifying_key, kid)?;
    }

    for name in ["SUPABASE_PUBLISHABLE_KEY", "SUPABASE_SECRET_KEY"] {
        let key = value(server, name)?;
        let cut = key.len().checked_sub(9).ok_or("invalid selfhost key")?;
        if !key.is_char_boundary(cut) || key.as_bytes().get(cut) != Some(&b'_') {
            return Err("invalid selfhost key");
        }
        let suffix = &key[cut + 1..];
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(
            format!("supabase-self-hosted|{}", &key[..cut]).as_bytes(),
        ));
        if suffix.len() != 8 || suffix != &expected[..8] {
            return Err("invalid selfhost key");
        }
    }

    if value(server, "API_EXTERNAL_URL")? != "https://portal.example.invalid/backend/auth/v1" {
        return Err("invalid selfhost URL");
    }
    let auth_url =
        Url::parse(value(server, "API_EXTERNAL_URL")?).map_err(|_| "invalid selfhost URL")?;
    for name in [
        "MAILER_URLPATHS_INVITE",
        "MAILER_URLPATHS_CONFIRMATION",
        "MAILER_URLPATHS_RECOVERY",
        "MAILER_URLPATHS_EMAIL_CHANGE",
    ] {
        let resolved = auth_url
            .join(value(server, name)?)
            .map_err(|_| "invalid selfhost URL")?;
        if resolved.path() != "/backend/auth/v1/verify" {
            return Err("invalid selfhost URL");
        }
    }
    let service_role = value(server, "SERVICE_ROLE_KEY")?;
    let secret_key = value(server, "SUPABASE_SECRET_KEY")?;
    if public
        .keys()
        .map(String::as_str)
        .ne(["VITE_SUPABASE_PUBLISHABLE_KEY", "VITE_SUPABASE_URL"])
        || public
            .values()
            .any(|entry| entry.contains(service_role) || entry.contains(secret_key))
    {
        return Err("invalid public selfhost environment");
    }

    for (name, expected) in [
        ("SMTP_HOST", "127.0.0.1"),
        ("SMTP_PORT", "2525"),
        ("SMTP_ADMIN_EMAIL", "no-reply@example.invalid"),
        ("SMTP_USER", value(server, "MAIL_RELAY_USERNAME")?),
        ("SMTP_PASS", value(server, "MAIL_RELAY_PASSWORD")?),
        ("PORTAL_MAIL_RELAY_URL", "http://mail-relay:8080"),
        ("PORTAL_TOTP_ENABLED", "false"),
        ("PORTAL_TOTP_SECURITY_MAIL_ENABLED", "false"),
    ] {
        if value(server, name)? != expected {
            return Err("invalid selfhost mail settings");
        }
    }
    let username = value(server, "MAIL_RELAY_USERNAME")?;
    let password = value(server, "MAIL_RELAY_PASSWORD")?;
    let control = value(server, "PORTAL_MAIL_RELAY_CONTROL_TOKEN")?;
    let valid_username = username
        .strip_prefix("relay-")
        .and_then(|s| s.strip_suffix("@internal.invalid"))
        .is_some_and(|middle| {
            middle.len() == 24
                && middle
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
    if !valid_username || password.len() < 40 || control.len() < 40 {
        return Err("invalid selfhost mail settings");
    }
    Ok(())
}
