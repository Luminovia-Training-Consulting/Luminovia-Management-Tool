//! Canonical ASCII-escaped JSON serialization and SHA-256 digest helpers.

use crate::hex::sha256_hex;
use serde_json::Value;
use std::collections::BTreeMap;

fn canonical_json_push_str(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c if c.is_ascii() => out.push(c),
            c => {
                let mut buf = [0u16; 2];
                for unit in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
}

fn canonical_json_write(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&n.to_string()),
        Value::String(s) => canonical_json_push_str(out, s),
        Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                canonical_json_write(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            let sorted: BTreeMap<&str, &Value> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            for (idx, (k, v)) in sorted.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                canonical_json_push_str(out, k);
                out.push(':');
                canonical_json_write(out, v);
            }
            out.push('}');
        }
    }
}

/// Produce canonical JSON matching Python's
/// `json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False)`.
pub fn canonical_json_string(value: &Value) -> String {
    let mut out = String::new();
    canonical_json_write(&mut out, value);
    out
}

/// Return the lowercase SHA-256 hex digest of [`canonical_json_string`].
pub fn canonical_digest(value: &Value) -> String {
    sha256_hex(canonical_json_string(value).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_digest_matches_python_ensure_ascii_true() {
        let val = json!([
            {"version": "20261214120000", "sha256": sha256_hex("SELECT 1;\r\n-- ä\n".as_bytes())},
            {"version": "20261214120001", "sha256": sha256_hex("SELECT 2;".as_bytes())},
        ]);
        assert_eq!(
            canonical_digest(&val),
            "88c7b525b4632043f8daf3dbb8bc72786d15dd7278fb1049c8498d1e2bc88f3b"
        );
        let emoji = json!({"label": "ä😀"});
        assert_eq!(
            canonical_json_string(&emoji),
            r#"{"label":"\u00e4\ud83d\ude00"}"#
        );
    }
}
