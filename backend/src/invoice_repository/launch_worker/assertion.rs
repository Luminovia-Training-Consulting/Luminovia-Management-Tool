//! Verify signed tool assertions against the active deployment key. Only the
//! untrusted issuer and deployment are used for the scoped key lookup.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rsa::{BigUint, Pkcs1v15Sign, RsaPublicKey, traits::PublicKeyParts};

const DEPLOYMENT: &str = "https://purl.imsglobal.org/spec/lti/claim/deployment_id";

fn decode(part: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(part).map_err(|_| BAD)
}

fn object(part: &str) -> Result<Value> {
    let v: Value = serde_json::from_slice(&decode(part)?).map_err(|_| BAD)?;
    if !v.is_object() {
        return Err(BAD);
    }
    Ok(v)
}

fn field<'a>(value: &'a Value, max: usize) -> Result<&'a str> {
    value
        .as_str()
        .filter(|s| {
            !s.is_empty()
                && s.encode_utf16().count() <= max
                && !s.bytes().any(|b| b < 32 || b == 127)
        })
        .ok_or(BAD)
}

fn seconds(value: &Value) -> Result<i64> {
    value
        .as_i64()
        .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_991)
        .ok_or(BAD)
}

fn lifetime(claims: &Value) -> Result<i64> {
    let now = jiff::Timestamp::now().as_second();
    let issued = seconds(&claims["iat"])?;
    let expiry = seconds(&claims["exp"])?;
    if expiry <= now
        || !(now - 330..=now + 30).contains(&issued)
        || !(1..=300).contains(&(expiry - issued))
        || claims
            .get("nbf")
            .map(seconds)
            .transpose()?
            .is_some_and(|at| at > now)
    {
        return Err(DENIED);
    }
    Ok(expiry)
}

pub(super) fn public_key(key: &Value, kid: &str) -> Result<RsaPublicKey> {
    if key["kty"] != "RSA"
        || key["kid"] != kid
        || key.get("alg").is_some_and(|a| a != "RS256")
        || key.get("use").is_some_and(|u| u != "sig")
        || key.get("key_ops").is_some_and(|v| {
            !v.as_array()
                .is_some_and(|ops| ops.iter().any(|op| op == "verify"))
        })
        || key.get("d").is_some()
    {
        return Err(DENIED);
    }
    let modulus = decode(field(&key["n"], 683)?)?;
    let exponent = decode(field(&key["e"], 8)?)?;
    let rsa = RsaPublicKey::new(
        BigUint::from_bytes_be(&modulus),
        BigUint::from_bytes_be(&exponent),
    )
    .map_err(|_| DENIED)?;
    if !(2048..=4096).contains(&rsa.n().bits()) {
        return Err(DENIED);
    }
    Ok(rsa)
}

pub(super) async fn verify(
    db: &mut PgConnection,
    installation: &str,
    credential: &str,
    audience: &str,
) -> Result<Value> {
    if credential.len() > 12_288 || audience.is_empty() {
        return Err(BAD);
    }
    let (signed, signature) = credential.rsplit_once('.').ok_or(BAD)?;
    let (header, payload) = signed.split_once('.').ok_or(BAD)?;
    let header = object(header)?;
    if header["alg"] != "RS256"
        || header.get("typ").is_some_and(|v| v != "JWT")
        || header
            .as_object()
            .ok_or(BAD)?
            .keys()
            .any(|k| !matches!(k.as_str(), "alg" | "kid" | "typ"))
    {
        return Err(DENIED);
    }
    let kid = field(&header["kid"], 80)?;
    let claims = object(payload)?;
    let iss = field(&claims["iss"], 255)?;
    let aud = &claims["aud"];
    if aud != audience
        && !aud
            .as_array()
            .is_some_and(|a| a.len() == 1 && a[0] == audience)
    {
        return Err(DENIED);
    }
    lifetime(&claims)?;
    let deployment = claims
        .get(DEPLOYMENT)
        .map(|d| d.as_str().ok_or(BAD))
        .transpose()?;
    let registration = lookup(db, installation, iss, deployment).await?;
    if registration.is_null() {
        return Err(DENIED);
    }
    let key = public_key(&registration["key"], kid)?;
    let signature = decode(signature)?;
    if signature.len() != key.size() {
        return Err(DENIED);
    }
    key.verify(
        Pkcs1v15Sign::new::<Sha256>(),
        &Sha256::digest(signed.as_bytes()),
        &signature,
    )
    .map_err(|_| DENIED)?;
    let expiry = lifetime(&claims)?;
    let at = jiff::Timestamp::from_second(expiry).map_err(|_| BAD)?;
    Ok(json!({"claims":claims, "registration":registration, "expiresAt":at.to_string()}))
}
