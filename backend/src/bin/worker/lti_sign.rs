//! Operator-provisioned RSA signing identity for the native LTI platform.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rsa::{BigUint, Pkcs1v15Sign, RsaPrivateKey, traits::PublicKeyParts};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::OpenOptions,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const CONFIG: &str = "invalid LTI signing configuration";
const MAX_KEY_FILE: u64 = 64 * 1024;
const CLAIM_PREFIX: &str = "https://purl.imsglobal.org/spec/lti/claim/";

pub(super) struct Signing {
    issuer: String,
    kid: String,
    public_n: String,
    public_e: String,
    key: RsaPrivateKey,
}

impl Signing {
    pub(super) fn load() -> Result<Self, &'static str> {
        let issuer = env::var("LUMINOVIA_LTI_ISSUER").map_err(|_| CONFIG)?;
        if !valid_issuer(&issuer) {
            return Err(CONFIG);
        }
        let path = env::var_os("LUMINOVIA_LTI_SIGNING_KEY_FILE").ok_or(CONFIG)?;
        let raw = private_file(Path::new(&path))?;
        let jwk: Value = serde_json::from_slice(raw.as_bytes()).map_err(|_| CONFIG)?;
        let object = jwk.as_object().ok_or(CONFIG)?;
        let kid = object.get("kid").and_then(Value::as_str).ok_or(CONFIG)?;
        let public_n = object.get("n").and_then(Value::as_str).ok_or(CONFIG)?;
        let public_e = object.get("e").and_then(Value::as_str).ok_or(CONFIG)?;
        let kty = object.get("kty").and_then(Value::as_str).ok_or(CONFIG)?;
        let d = object.get("d").and_then(Value::as_str).ok_or(CONFIG)?;
        if kty != "RSA"
            || !key_id(kid)
            || object.get("alg").is_some_and(|value| value != "RS256")
            || object.get("use").is_some_and(|value| value != "sig")
            || object.get("key_ops").is_some_and(|value| {
                !value
                    .as_array()
                    .is_some_and(|ops| ops.iter().any(|op| op == "sign"))
            })
        {
            return Err(CONFIG);
        }
        let n = biguint(public_n)?;
        let e = biguint(public_e)?;
        let d = biguint(d)?;
        let p = biguint(object.get("p").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let q = biguint(object.get("q").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let dp = biguint(object.get("dp").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let dq = biguint(object.get("dq").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let qi = biguint(object.get("qi").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let one = BigUint::from(1u8);
        if !(2048..=4096).contains(&n.bits())
            || p <= one
            || q <= one
            || &p * &q != n
            || dp != &d % (&p - &one)
            || dq != &d % (&q - &one)
            || qi >= p
            || (&qi * &q) % &p != one
        {
            return Err(CONFIG);
        }
        let key = RsaPrivateKey::from_components(n, e, d, vec![p, q]).map_err(|_| CONFIG)?;
        if !(2048..=4096).contains(&key.n().bits()) {
            return Err(CONFIG);
        }
        Ok(Self {
            issuer,
            kid: kid.to_owned(),
            public_n: public_n.to_owned(),
            public_e: public_e.to_owned(),
            key,
        })
    }

    pub(super) fn issuer(&self) -> &str {
        &self.issuer
    }

    pub(super) fn jwks(&self) -> Value {
        json!({"keys":[{
            "kty":"RSA",
            "kid":self.kid,
            "n":self.public_n,
            "e":self.public_e,
            "use":"sig",
            "alg":"RS256"
        }]})
    }

    pub(super) fn sign(&self, launch: &Value, nonce: &str, claims: &Value) -> Result<String, ()> {
        let message = launch
            .get("message_claims")
            .and_then(Value::as_object)
            .ok_or(())?;
        let token = launch
            .get("token_claims")
            .and_then(Value::as_object)
            .ok_or(())?;
        let iat = token.get("iat").and_then(Value::as_i64).ok_or(())?;
        let exp = token.get("exp").and_then(Value::as_i64).ok_or(())?;
        let jti = token.get("jti").and_then(Value::as_str).ok_or(())?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ())?
            .as_secs() as i64;
        if exp.checked_sub(iat) != Some(120)
            || exp <= now
            || !super::lti_http::uuid(jti)
            || !claims.is_object()
        {
            return Err(());
        }
        let subject = launch.get("subject").and_then(Value::as_str).ok_or(())?;
        let client_id = launch.get("client_id").and_then(Value::as_str).ok_or(())?;
        let mut payload = Map::new();
        payload.insert("iss".into(), json!(self.issuer));
        payload.insert("sub".into(), json!(subject));
        payload.insert("aud".into(), json!(client_id));
        payload.insert("iat".into(), json!(iat));
        payload.insert("exp".into(), json!(exp));
        payload.insert("jti".into(), json!(jti));
        payload.insert("nonce".into(), json!(nonce));
        for (name, value) in claims.as_object().ok_or(())? {
            payload.insert(name.clone(), value.clone());
        }
        for (name, value) in message {
            payload.insert(format!("{CLAIM_PREFIX}{name}"), value.clone());
        }
        let header = json!({"alg":"RS256","typ":"JWT","kid":self.kid});
        let encoded_header = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).map_err(|_| ())?);
        let encoded_payload =
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&Value::Object(payload)).map_err(|_| ())?);
        let signing_input = format!("{encoded_header}.{encoded_payload}");
        let digest = Sha256::digest(signing_input.as_bytes());
        let signature = self
            .key
            .sign_with_rng(
                &mut rand::rngs::OsRng,
                Pkcs1v15Sign::new::<Sha256>(),
                &digest,
            )
            .map_err(|_| ())?;
        Ok(format!(
            "{signing_input}.{}",
            URL_SAFE_NO_PAD.encode(signature)
        ))
    }
}

fn private_file(path: &Path) -> Result<Zeroizing<String>, &'static str> {
    if !path.is_absolute() {
        return Err(CONFIG);
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)
        .map_err(|_| CONFIG)?;
    let before = file.metadata().map_err(|_| CONFIG)?;
    if !before.is_file()
        || before.permissions().mode() & 0o077 != 0
        || before.len() == 0
        || before.len() > MAX_KEY_FILE
    {
        return Err(CONFIG);
    }
    let mut bytes = Vec::with_capacity(before.len() as usize);
    file.take(MAX_KEY_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| CONFIG)?;
    let after = std::fs::metadata(path).map_err(|_| CONFIG)?;
    if bytes.len() as u64 != before.len()
        || before.dev() != after.dev()
        || before.ino() != after.ino()
    {
        return Err(CONFIG);
    }
    Ok(Zeroizing::new(
        String::from_utf8(bytes).map_err(|_| CONFIG)?,
    ))
}

fn biguint(value: &str) -> Result<BigUint, &'static str> {
    if value.is_empty()
        || value.len() > 683
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(CONFIG);
    }
    let decoded = Zeroizing::new(URL_SAFE_NO_PAD.decode(value).map_err(|_| CONFIG)?);
    if decoded.is_empty() || URL_SAFE_NO_PAD.encode(&*decoded) != value {
        return Err(CONFIG);
    }
    Ok(BigUint::from_bytes_be(&decoded))
}

fn valid_issuer(value: &str) -> bool {
    if value.is_empty()
        || value.encode_utf16().count() > 1500
        || !value.starts_with("https://")
        || value.contains('?')
        || value
            .chars()
            .any(|character| character.is_whitespace() || character == '\\')
    {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(value) else {
        return false;
    };
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none_or(str::is_empty)
}

fn key_id(value: &str) -> bool {
    (1..=80).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}
