//! Operator-provisioned RSA signing identity for the native LTI platform.
use aws_lc_rs::{
    rand::SystemRandom,
    rsa::{KeyPair, KeyPairComponents, PublicKeyComponents},
    signature::RSA_PKCS1_SHA256,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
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
    key: KeyPair,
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
        let n = decode_uint(public_n)?;
        let e = decode_uint(public_e)?;
        let d = decode_uint(d)?;
        let p = decode_uint(object.get("p").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let q = decode_uint(object.get("q").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let dp = decode_uint(object.get("dp").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let dq = decode_uint(object.get("dq").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let qi = decode_uint(object.get("qi").and_then(Value::as_str).ok_or(CONFIG)?)?;
        let n_bits = rsa_bit_width(&n).ok_or(CONFIG)?;
        if !(2048..=4096).contains(&n_bits) {
            return Err(CONFIG);
        }
        let components = KeyPairComponents {
            public_key: PublicKeyComponents {
                n: n.as_slice(),
                e: e.as_slice(),
            },
            d: d.as_slice(),
            p: p.as_slice(),
            q: q.as_slice(),
            dP: dp.as_slice(),
            dQ: dq.as_slice(),
            qInv: qi.as_slice(),
        };
        // Validates n == p*q, d*e == 1 (mod p-1, q-1), dP, dQ, and qInv via RSA_check_key.
        let key = KeyPair::from_components(&components).map_err(|_| CONFIG)?;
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
        // aws-lc-rs hashes signing_input with SHA-256 and applies RSA blinding.
        let mut signature = vec![0u8; self.key.public_modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                signing_input.as_bytes(),
                &mut signature,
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

fn decode_uint(value: &str) -> Result<Zeroizing<Vec<u8>>, &'static str> {
    if value.is_empty()
        || value.len() > 683
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(CONFIG);
    }
    let decoded = Zeroizing::new(URL_SAFE_NO_PAD.decode(value).map_err(|_| CONFIG)?);
    if decoded.is_empty()
        || decoded[0] == 0
        || decoded.len() > 512
        || URL_SAFE_NO_PAD.encode(&*decoded) != value
    {
        return Err(CONFIG);
    }
    Ok(decoded)
}

fn rsa_bit_width(bytes: &[u8]) -> Option<usize> {
    let &first = bytes.first()?;
    if first == 0 {
        return None;
    }
    bytes
        .len()
        .checked_mul(8)?
        .checked_sub(first.leading_zeros() as usize)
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
    use aws_lc_rs::{
        encoding::{AsDer, Pkcs8V1Der},
        rsa::KeySize,
        signature::{KeyPair as _, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey},
    };

    const RSA_PKCS8_ALG_ID: &[u8] = &[
        0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01, 0x05, 0x00,
    ];

    fn read_der_tlv(input: &[u8], expected_tag: u8) -> Result<(&[u8], &[u8]), &'static str> {
        let (&tag, rest) = input.split_first().ok_or("truncated DER tag")?;
        if tag != expected_tag {
            return Err("unexpected DER tag");
        }
        let (&first_len, rest) = rest.split_first().ok_or("truncated DER length")?;
        let (len, rest) = if first_len < 0x80 {
            (usize::from(first_len), rest)
        } else {
            let len_bytes = usize::from(first_len & 0x7f);
            if len_bytes == 0 || len_bytes > 4 {
                return Err("invalid DER length");
            }
            let (octets, rest) = rest
                .split_at_checked(len_bytes)
                .ok_or("truncated DER length bytes")?;
            if octets.first() == Some(&0) {
                return Err("non-minimal DER length");
            }
            let raw_len = octets
                .iter()
                .fold(0u32, |acc, &b| (acc << 8) | u32::from(b));
            let len = usize::try_from(raw_len).map_err(|_| "DER length overflow")?;
            if len < 0x80 {
                return Err("non-minimal DER length");
            }
            (len, rest)
        };
        rest.split_at_checked(len).ok_or("truncated DER value")
    }

    fn read_der_uint(input: &[u8]) -> Result<(&[u8], &[u8]), &'static str> {
        let (value, rest) = read_der_tlv(input, 0x02)?;
        let (&first, tail) = value.split_first().ok_or("empty DER integer")?;
        if first & 0x80 != 0 {
            return Err("negative DER integer");
        }
        if first == 0 {
            let Some(&next) = tail.first() else {
                return Ok((value, rest));
            };
            if next & 0x80 == 0 {
                return Err("non-minimal DER integer");
            }
            return Ok((tail, rest));
        }
        Ok((value, rest))
    }

    fn pkcs8_rsa_jwk_components(pkcs8: &[u8]) -> Result<[Zeroizing<String>; 8], &'static str> {
        let (outer, trailing) = read_der_tlv(pkcs8, 0x30)?;
        if !trailing.is_empty() {
            return Err("trailing PKCS#8 bytes");
        }
        let (version, rest) = read_der_uint(outer)?;
        if version != [0] {
            return Err("unsupported PKCS#8 version");
        }
        let (alg_id, rest) = read_der_tlv(rest, 0x30)?;
        if alg_id != RSA_PKCS8_ALG_ID {
            return Err("unexpected PKCS#8 algorithm identifier");
        }
        let (private_key_octet, rest) = read_der_tlv(rest, 0x04)?;
        if !rest.is_empty() {
            return Err("unexpected PKCS#8 field");
        }
        let (rsa_seq, trailing) = read_der_tlv(private_key_octet, 0x30)?;
        if !trailing.is_empty() {
            return Err("trailing RSAPrivateKey bytes");
        }
        let (rsa_ver, mut rest) = read_der_uint(rsa_seq)?;
        if rsa_ver != [0] {
            return Err("unsupported RSAPrivateKey version");
        }
        let mut out = std::array::from_fn(|_| Zeroizing::new(String::new()));
        for slot in &mut out {
            let (int_bytes, next) = read_der_uint(rest)?;
            if int_bytes.first() == Some(&0) {
                return Err("zero RSA private key component");
            }
            *slot = Zeroizing::new(URL_SAFE_NO_PAD.encode(int_bytes));
            rest = next;
        }
        if !rest.is_empty() {
            return Err("unexpected RSAPrivateKey field");
        }
        Ok(out)
    }

    #[test]
    fn imports_rsa_jwk_checks_crt_and_signs_rs256_launch() {
        let key = KeyPair::generate(KeySize::Rsa2048).unwrap();
        let pkcs8 = AsDer::<Pkcs8V1Der>::as_der(&key).unwrap();
        let [n, e, d, p, q, dp, dq, qi] = pkcs8_rsa_jwk_components(pkcs8.as_ref()).unwrap();
        let jwk = json!({
            "kty": "RSA",
            "kid": "test-key",
            "alg": "RS256",
            "use": "sig",
            "key_ops": ["sign"],
            "n": n.as_str(),
            "e": e.as_str(),
            "d": d.as_str(),
            "p": p.as_str(),
            "q": q.as_str(),
            "dp": dp.as_str(),
            "dq": dq.as_str(),
            "qi": qi.as_str(),
        });
        let issuer = "https://lms.example";
        let signing = Signing::from_jwk(issuer.into(), &jwk).unwrap();
        for field in ["dp", "dq", "qi"] {
            for tampered in ["AA", "AQ"] {
                let mut invalid = jwk.clone();
                invalid[field] = json!(tampered);
                assert!(
                    Signing::from_jwk(issuer.into(), &invalid).is_err(),
                    "{field}={tampered}"
                );
            }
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
        UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key.public_key().as_ref())
            .verify(input.as_bytes(), &signature)
            .unwrap();
        assert_eq!(signing.jwks()["keys"][0]["n"], jwk["n"]);
    }
}
