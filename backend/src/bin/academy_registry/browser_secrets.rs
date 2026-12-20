//! Scan only public delivery files. Never return the matching bytes.
#[path = "../common/api_key_prefix.rs"]
mod api_key_prefix;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

fn token(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')
}

fn private_key(mut label: &str) -> bool {
    loop {
        if label.starts_with("PRIVATE KEY-----") {
            return true;
        }
        let n = label
            .bytes()
            .take_while(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            .count();
        if n == 0 || label.as_bytes().get(n) != Some(&b' ') {
            return false;
        }
        label = &label[n + 1..];
    }
}

fn privileged(payload: &[u8]) -> bool {
    let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload) else {
        return false;
    };
    #[derive(serde::Deserialize)]
    struct Claims {
        role: String,
    }
    serde_json::from_slice::<Claims>(&bytes)
        .is_ok_and(|claims| matches!(claims.role.as_str(), "service_role" | "supabase_admin"))
}

pub(super) fn contains(source: &str) -> bool {
    if source.split("-----BEGIN ").skip(1).any(private_key)
        || source
            .match_indices(api_key_prefix::SECRET)
            .any(|(i, prefix)| {
                source.as_bytes()[i + prefix.len()..]
                    .get(..16)
                    .is_some_and(|s| s.iter().copied().all(token))
            })
    {
        return true;
    }
    // Scan each base64url segment once, including malformed JWT lookalikes.
    let mut segments = source.as_bytes().split(|&b| b == b'.');
    let Some(mut header) = segments.next() else {
        return false;
    };
    let Some(mut payload) = segments.next() else {
        return false;
    };
    for signature in segments {
        if payload.len() >= 8
            && payload.iter().copied().all(token)
            && signature
                .get(..8)
                .is_some_and(|s| s.iter().copied().all(token))
        {
            let suffix = header.rsplit(|&b| !token(b)).next().unwrap_or_default();
            if suffix.len() > 3 && suffix.windows(3).any(|s| s == b"eyJ") && privileged(payload) {
                return true;
            }
        }
        header = payload;
        payload = signature;
    }
    false
}
