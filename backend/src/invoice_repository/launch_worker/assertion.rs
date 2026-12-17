//! Verify signed tool assertions against the active deployment key. Only the
//! untrusted issuer and deployment are used for the scoped key lookup.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rsa::{BoxedUint, Pkcs1v15Sign, PublicKey, traits::PublicKeyParts};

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

fn field(value: &Value, max: usize) -> Result<&str> {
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

pub(super) fn public_key(key: &Value, kid: &str) -> Result<PublicKey> {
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
    let integer = |bytes: &[u8]| {
        if bytes.is_empty() || bytes[0] == 0 {
            return Err(DENIED);
        }
        BoxedUint::from_be_slice(bytes, (bytes.len() * 8) as u32).map_err(|_| DENIED)
    };
    PublicKey::new_with_size_limits(integer(&modulus)?, integer(&exponent)?, 2048..=4096)
        .map_err(|_| DENIED)
}

fn verify_signature(key: &PublicKey, signed: &[u8], signature: &[u8]) -> Result<()> {
    use rsa::sha2::{Digest, Sha256};
    if signature.len() != key.size() {
        return Err(DENIED);
    }
    key.verify(
        Pkcs1v15Sign::new::<Sha256>(),
        &Sha256::digest(signed),
        signature,
    )
    .map_err(|_| DENIED)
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
    verify_signature(&key, signed.as_bytes(), &signature)?;
    let expiry = lifetime(&claims)?;
    let at = jiff::Timestamp::from_second(expiry).map_err(|_| BAD)?;
    Ok(json!({"claims":claims, "registration":registration, "expiresAt":at.to_string()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rs256_accepts_independent_signature_only_for_bound_message_and_key() {
        // Fixed external PKCS#1 v1.5 / SHA-256 vector. No private material.
        let mut jwk = json!({"kid":"tool","kty":"RSA","e":"AQAB","n":"jxfNNGkzZg5qVm947R0uevUX1V1JE-mfZ8-DsGkffB51EOtKghpwWn1j3P6qCSeagiFCxzO5L7bKjniYGB9qKuLSslOeKzL-qf3CNVnQoLBqMTkIMh6oG7C1dGo0mWxT1CgbeNUYX6rzvFCX6Yyut_C-_bGFG60CKLQSCuheY9T7LsMNoKCzoRFG-CFWt-KcA6ir0DoJi9bC-9-Smvi_GfyDvDM5TzSCvNiEbMUTNc2VMWepnXwCdYDexVDqNQ6xXJa8PWlMAgiy5DxjWmla82l_eqVwPN6binEuQ7OQAL2W5i-WjUs2bh_T-8j0hE495hNgOootjUKe0QueythMLw"});
        let sig = decode("PTXFGqQJPK6P_FpPo_HkyMHO06xHbwSaYZ4OEMw3B6MfoBjwD4M_7MduE05sjI7t_J98Nw0SvDY6fjXqW-JW5dZv98YlOAKS3PSkosBwbOZMUiBPrr4y6AGd-bXEbiDpbeQS-8BfZ280bvu70ZMwkX-cwqzk5hVXbD_4MNdwC2erCKXvmJ9PqP2NMvTG9A_M2aB2FoHc5s5DDoFqfSWKtHfVk6akD3-sMCS6azSQQPheSPHs--UX2CVqlDEvRrHqwyjuZ5ZI3Tnvf98zHtu8_mWGBrNdLarxzrGoAqrkOeUj5pX_c5ZAHwT7AhjfWvo04Xe0GI-A33h_VV4LZ8a5_g").unwrap();
        let key = public_key(&jwk, "tool").unwrap();
        assert!(verify_signature(&key, b"header.payload", &sig).is_ok());
        assert!(verify_signature(&key, b"header.changed", &sig).is_err());
        assert!(verify_signature(&key, b"header.payload", &sig[1..]).is_err());
        assert!(public_key(&jwk, "other").is_err());
        for n in [vec![], vec![0; 256], vec![255; 255], vec![255; 513]] {
            jwk["n"] = json!(URL_SAFE_NO_PAD.encode(n));
            assert!(public_key(&jwk, "tool").is_err());
        }
    }
}
