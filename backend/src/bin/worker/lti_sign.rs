//! Operator-provisioned RSA signing identity for the native LTI platform.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use rsa::{BoxedUint, PrivateKey, sha2::Sha256, traits::PrivateKeyParts};
use serde_json::{Map, Value, json};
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
    key: PrivateKey,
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
        Self::from_jwk(issuer, &jwk)
    }

    fn from_jwk(issuer: String, jwk: &Value) -> Result<Self, &'static str> {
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
        if !(2048..=4096).contains(&n.bit_width()) {
            return Err(CONFIG);
        }
        let key = PrivateKey::from_components(n, e, d, vec![p, q]).map_err(|_| CONFIG)?;
        let qinv = Zeroizing::new(key.qinv().ok_or(CONFIG)?.retrieve());
        if key.dp() != Some(&dp) || key.dq() != Some(&dq) || *qinv != qi {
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
            || !super::uuid(jti)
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
        // RSA's getrandom feature supplies an OS RNG for private-operation blinding.
        let signature = self
            .key
            .pkcs1v15_sign::<Sha256>(signing_input.as_bytes())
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

fn biguint(value: &str) -> Result<BoxedUint, &'static str> {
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
    BoxedUint::from_be_slice(&decoded, 4096).map_err(|_| CONFIG)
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

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::{Generate, traits::PublicKeyParts};

    #[test]
    fn imports_rsa_jwk_checks_crt_and_signs_rs256_launch() {
        let key = PrivateKey::try_generate().unwrap();
        let encode =
            |value: &BoxedUint| URL_SAFE_NO_PAD.encode(value.to_be_bytes_trimmed_vartime());
        let jwk = json!({
            "kty": "RSA",
            "kid": "test-key",
            "alg": "RS256",
            "use": "sig",
            "key_ops": ["sign"],
            "n": URL_SAFE_NO_PAD.encode(key.n_bytes()),
            "e": URL_SAFE_NO_PAD.encode(key.e_bytes()),
            "d": encode(key.d()),
            "p": encode(key.primes()[0].as_ref()),
            "q": encode(key.primes()[1].as_ref()),
            "dp": encode(key.dp().unwrap()),
            "dq": encode(key.dq().unwrap()),
            "qi": encode(&key.qinv().unwrap().retrieve()),
        });
        let issuer = "https://lms.example";
        let signing = Signing::from_jwk(issuer.into(), &jwk).unwrap();
        for field in ["dp", "dq", "qi"] {
            let mut invalid = jwk.clone();
            invalid[field] = json!("AA");
            assert!(
                Signing::from_jwk(issuer.into(), &invalid).is_err(),
                "{field}"
            );
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let token = signing
            .sign(
                &json!({
                    "subject": "learner",
                    "client_id": "tool",
                    "message_claims": {},
                    "token_claims": {
                        "iat": now,
                        "exp": now + 120,
                        "jti": "123e4567-e89b-12d3-a456-426614174000",
                    }
                }),
                "test-nonce",
                &json!({}),
            )
            .unwrap();
        let (input, signature) = token.rsplit_once('.').unwrap();
        let signature = URL_SAFE_NO_PAD.decode(signature).unwrap();
        key.to_public_key()
            .pkcs1v15_verify::<Sha256>(input.as_bytes(), &signature)
            .unwrap();
        assert_eq!(signing.jwks()["keys"][0]["n"], jwk["n"]);
    }
}
