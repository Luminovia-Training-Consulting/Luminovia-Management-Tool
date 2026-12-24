use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

/// Validated VAPID application server credentials.
pub struct Vapid {
    public: String,
    signing: SigningKey,
    subject: String,
}

impl Vapid {
    pub(crate) fn new(public: &str, private: &str, subject: &str) -> Result<Self, ()> {
        if public.len() != 87
            || private.len() != 43
            || !public
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !private
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || subject.len() > 320
            || !subject.starts_with("mailto:")
            || subject[7..].starts_with('@')
            || subject.ends_with('@')
            || subject.chars().any(|c| c.is_control() || c.is_whitespace())
            || subject[7..].matches('@').count() != 1
        {
            return Err(());
        }
        let public_bytes = URL_SAFE_NO_PAD.decode(public).map_err(|_| ())?;
        let private_bytes =
            zeroize::Zeroizing::new(URL_SAFE_NO_PAD.decode(private).map_err(|_| ())?);
        if public_bytes.len() != 65
            || public_bytes[0] != 4
            || private_bytes.len() != 32
            || URL_SAFE_NO_PAD.encode(&public_bytes) != public
        {
            return Err(());
        }
        let signing = SigningKey::from_slice(&private_bytes).map_err(|_| ())?;
        if signing.verifying_key().to_sec1_point(false).as_bytes() != public_bytes {
            return Err(());
        }
        Ok(Self {
            public: public.to_owned(),
            signing,
            subject: subject.to_owned(),
        })
    }

    pub(crate) fn authorization(&self, origin: &str) -> Result<String, ()> {
        let url = reqwest::Url::parse(origin).map_err(|_| ())?;

        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || !matches!(url.path(), "" | "/")
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(());
        }
        let audience = url.origin().ascii_serialization();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ())?
            .as_secs();
        let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(
                &json!({"aud": audience, "exp": now + 12 * 60 * 60, "sub": self.subject}),
            )
            .map_err(|_| ())?,
        );
        let unsigned = format!("{header}.{claims}");
        let signature: Signature = self.signing.sign(unsigned.as_bytes());
        let token = format!(
            "{unsigned}.{}",
            URL_SAFE_NO_PAD.encode(signature.to_bytes())
        );
        Ok(format!("vapid t={token}, k={}", self.public))
    }
}
