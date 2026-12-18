use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use hmac::{Hmac, Mac};
use luminovia_backend::hex::encode_lower;
use p256::ecdsa::{SigningKey, signature::Signer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type HmacSha256 = Hmac<Sha256>;
const ERR: &str = "key generation failed";

pub(super) fn generate() -> Result<BTreeMap<String, String>, &'static str> {
    let jwt_secret = URL_SAFE_NO_PAD.encode(random(48)?);
    let signing = loop {
        if let Ok(k) = SigningKey::from_slice(&random(32)?) {
            break k;
        }
    };
    let point = signing.verifying_key().to_encoded_point(false);
    let mut raw_kid = random(16)?;
    raw_kid[6] = (raw_kid[6] & 0x0f) | 0x40;
    raw_kid[8] = (raw_kid[8] & 0x3f) | 0x80;
    let kid = format!(
        "{}-{}-{}-{}-{}",
        encode_lower(&raw_kid[..4]),
        encode_lower(&raw_kid[4..6]),
        encode_lower(&raw_kid[6..8]),
        encode_lower(&raw_kid[8..10]),
        encode_lower(&raw_kid[10..])
    );
    let public = json!({"kty":"EC","kid":kid,"use":"sig","key_ops":["verify"],"alg":"ES256","ext":true,"crv":"P-256","x":URL_SAFE_NO_PAD.encode(point.x().ok_or(ERR)?),"y":URL_SAFE_NO_PAD.encode(point.y().ok_or(ERR)?)});
    let mut private = public.clone();
    private["key_ops"] = json!(["sign", "verify"]);
    private["d"] = json!(URL_SAFE_NO_PAD.encode(signing.to_bytes()));
    let oct = json!({"kty":"oct","k":URL_SAFE_NO_PAD.encode(jwt_secret.as_bytes()),"alg":"HS256"});
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "clock unavailable")?
        .as_secs();
    let payload =
        |role: &str| json!({"role":role,"iss":"supabase","iat":now,"exp":now + 5*365*86400});
    let legacy = |role: &str| -> Result<String, &'static str> {
        let data = jwt_data(json!({"alg":"HS256","typ":"JWT"}), payload(role))?;
        let mut mac = HmacSha256::new_from_slice(jwt_secret.as_bytes()).map_err(|_| ERR)?;
        mac.update(data.as_bytes());
        Ok(format!(
            "{data}.{}",
            URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
        ))
    };
    let asymmetric = |role: &str| -> Result<String, &'static str> {
        let data = jwt_data(json!({"alg":"ES256","typ":"JWT","kid":kid}), payload(role))?;
        let sig: p256::ecdsa::Signature = signing.try_sign(data.as_bytes()).map_err(|_| ERR)?;
        Ok(format!("{data}.{}", URL_SAFE_NO_PAD.encode(sig.to_bytes())))
    };
    let opaque = |prefix: &str| -> Result<String, &'static str> {
        let mid = format!("{prefix}{}", &URL_SAFE_NO_PAD.encode(random(17)?)[..22]);
        let checksum = URL_SAFE_NO_PAD.encode(Sha256::digest(
            format!("supabase-self-hosted|{mid}").as_bytes(),
        ));
        Ok(format!("{mid}_{}", &checksum[..8]))
    };
    let mut out = BTreeMap::new();
    for (k, v) in [
        ("JWT_SECRET", jwt_secret.clone()),
        ("JWT_KEYS", json!([private, oct]).to_string()),
        ("JWT_JWKS", json!({"keys":[public,oct]}).to_string()),
        ("ANON_KEY", legacy("anon")?),
        ("SERVICE_ROLE_KEY", legacy("service_role")?),
        ("ANON_KEY_ASYMMETRIC", asymmetric("anon")?),
        ("SERVICE_ROLE_KEY_ASYMMETRIC", asymmetric("service_role")?),
        ("SUPABASE_PUBLISHABLE_KEY", opaque("sb_publishable_")?),
        ("SUPABASE_SECRET_KEY", opaque("sb_secret_")?),
    ] {
        out.insert(k.into(), v);
    }
    let relay_user = format!("relay-{}@internal.invalid", encode_lower(&random(12)?));
    let relay_pass = URL_SAFE_NO_PAD.encode(random(32)?);
    let relay_token = URL_SAFE_NO_PAD.encode(random(32)?);
    for (k, v) in [
        ("MAIL_RELAY_USERNAME", relay_user.clone()),
        ("MAIL_RELAY_PASSWORD", relay_pass.clone()),
        ("PORTAL_MAIL_RELAY_CONTROL_TOKEN", relay_token),
        ("SMTP_USER", relay_user),
        ("SMTP_PASS", relay_pass),
        ("POSTGRES_PASSWORD", encode_lower(&random(32)?)),
        ("SECRET_KEY_BASE", STANDARD.encode(random(48)?)),
        ("REALTIME_DB_ENC_KEY", encode_lower(&random(8)?)),
        ("DASHBOARD_PASSWORD", encode_lower(&random(32)?)),
        ("S3_PROTOCOL_ACCESS_KEY_ID", encode_lower(&random(16)?)),
        ("S3_PROTOCOL_ACCESS_KEY_SECRET", encode_lower(&random(32)?)),
    ] {
        out.insert(k.into(), v);
    }
    Ok(out)
}
fn jwt_data(header: Value, payload: Value) -> Result<String, &'static str> {
    let h = serde_json::to_vec(&header).map_err(|_| ERR)?;
    let p = serde_json::to_vec(&payload).map_err(|_| ERR)?;
    Ok(format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(h),
        URL_SAFE_NO_PAD.encode(p)
    ))
}
fn random(n: usize) -> Result<Vec<u8>, &'static str> {
    let mut b = vec![0; n];
    getrandom::fill(&mut b).map_err(|_| ERR)?;
    Ok(b)
}
