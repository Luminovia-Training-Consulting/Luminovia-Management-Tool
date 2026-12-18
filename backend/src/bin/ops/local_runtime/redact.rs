//! Output and log redaction for local runtime credentials, JWTs, API keys, and DB URLs.
//!
//! Ported from `scripts/runtime-lib.mjs` (`redact`) and `scripts/runtime-safety.test.mjs`.

use super::super::local_ops;
use std::path::Path;

fn is_upper_secret_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        && (s.contains("KEY")
            || s.contains("SECRET")
            || s.contains("PASSWORD")
            || s.contains("TOKEN"))
}

fn redact_json_secrets(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'"'
            && let Some(key_end_rel) = bytes[i + 1..].iter().position(|&b| b == b'"')
        {
            let key_start = i + 1;
            let key_end = key_start + key_end_rel;
            let key = &input[key_start..key_end];
            if is_upper_secret_ident(key) {
                let mut pos = key_end + 1;
                while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                if pos < bytes.len() && bytes[pos] == b':' {
                    pos += 1;
                    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                        pos += 1;
                    }
                    if pos < bytes.len()
                        && bytes[pos] == b'"'
                        && let Some(val_end_rel) = bytes[pos + 1..].iter().position(|&b| b == b'"')
                    {
                        let val_end = pos + 1 + val_end_rel;
                        out.push_str(&input[i..=pos]);
                        out.push_str("[redacted]\"");
                        i = val_end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_env_lines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for chunk in input.split_inclusive('\n') {
        let (line, nl) = chunk.strip_suffix('\n').map_or((chunk, ""), |l| (l, "\n"));
        let (line, cr) = line.strip_suffix('\r').map_or((line, ""), |l| (l, "\r"));
        if let Some((key, _val)) = line.split_once('=')
            && is_upper_secret_ident(key)
        {
            out.push_str(key);
            out.push_str("=[redacted]");
            out.push_str(cr);
            out.push_str(nl);
            continue;
        }
        out.push_str(chunk);
    }
    out
}

fn is_word_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn redact_jwts(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"eyJ") && (i == 0 || !is_word_char(bytes[i - 1])) {
            let mut pos = i + 3;
            while pos < bytes.len() && is_token_char(bytes[pos]) {
                pos += 1;
            }
            if pos < bytes.len() && bytes[pos] == b'.' {
                pos += 1;
                let s2 = pos;
                while pos < bytes.len() && is_token_char(bytes[pos]) {
                    pos += 1;
                }
                if pos > s2 && pos < bytes.len() && bytes[pos] == b'.' {
                    pos += 1;
                    let s3 = pos;
                    while pos < bytes.len() && is_token_char(bytes[pos]) {
                        pos += 1;
                    }
                    if pos > s3 && (pos == bytes.len() || !is_word_char(bytes[pos])) {
                        out.push_str("[redacted JWT]");
                        i = pos;
                        continue;
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_supabase_keys(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let mut matched = false;
        for prefix in [b"sb_secret_".as_slice(), b"sb_publishable_".as_slice()] {
            if bytes[i..].starts_with(prefix) && (i == 0 || !is_word_char(bytes[i - 1])) {
                let mut pos = i + prefix.len();
                let start = pos;
                while pos < bytes.len() && is_token_char(bytes[pos]) {
                    pos += 1;
                }
                if pos > start && (pos == bytes.len() || !is_word_char(bytes[pos])) {
                    out.push_str("[redacted key]");
                    i = pos;
                    matched = true;
                    break;
                }
            }
        }
        if matched {
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_postgres_urls(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let matched = if bytes[i..].starts_with(b"postgresql://") {
            Some(13)
        } else if bytes[i..].starts_with(b"postgres://") {
            Some(11)
        } else {
            None
        };
        if let Some(plen) = matched {
            let mut pos = i + plen;
            while pos < bytes.len()
                && !bytes[pos].is_ascii_whitespace()
                && !matches!(bytes[pos], b'"' | b'\'')
            {
                pos += 1;
            }
            if pos > i + plen {
                out.push_str("postgresql://[redacted]");
                i = pos;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Redacts known key/JWT/database patterns and saved `.env.test.local` secrets.
pub fn redact(checkout: &Path, value: &str) -> String {
    let mut text = redact_json_secrets(value);
    text = redact_env_lines(&text);
    for (key, secret) in local_ops::read_env_file(&checkout.join(".env.test.local")) {
        if (key.contains("KEY")
            || key.contains("SECRET")
            || key.contains("PASSWORD")
            || key.contains("TOKEN"))
            && secret.len() >= 8
        {
            text = text.replace(&secret, "[redacted local credential]");
        }
    }
    text = redact_jwts(&text);
    text = redact_supabase_keys(&text);
    redact_postgres_urls(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_status_secrets_jwts_modern_keys_and_postgres_urls() {
        let dir = tempfile::tempdir().unwrap();
        let jwt = [
            "eyJhbGciOiJIUzI1NiJ9",
            "eyJyb2xlIjoiYW5vbiJ9",
            "SignatureSecret",
        ]
        .join(".");
        let sb_key = ["sb_secret_", "testing_key"].concat();
        let pg_url = [
            "postgresql://",
            "postgres:password@127.0.0.1:54322/postgres",
        ]
        .concat();
        let input = serde_json::json!({
            "JWT_SECRET": "plain-unprefixed-signing-secret",
            "S3_PROTOCOL_ACCESS_KEY_ID": "plain-access-id",
            "S3_PROTOCOL_ACCESS_KEY_SECRET": "plain-access-secret",
            "SERVICE_ROLE_KEY": jwt,
            "SECRET_KEY": sb_key,
            "DB_URL": pg_url,
        })
        .to_string();
        let safe = redact(dir.path(), &input);
        for token in [
            "plain-unprefixed-signing-secret",
            "plain-access-id",
            "plain-access-secret",
            jwt.as_str(),
            sb_key.as_str(),
            "postgres:password@",
        ] {
            assert!(!safe.contains(token), "leaked {token} in {safe}");
        }
        assert!(safe.contains("[redacted"));
    }
}
