//! Compare a release's public build identity with an operator-provided instance snapshot.
//!
//! `--verify-public-build` reads at most 8 MiB of UTF-8 JSON from stdin with this schema:
//! `{ "instance": { "publishableKey": "...", "publicUrl": "https://..." },
//!    "manifest": { "publicBuild": { "apiUrl": "https://...",
//!                                         "publishableKeySha256": "<64 lowercase hex>" } }`.
//! The key is hashed in memory and is never included in output or error text. This comparator has
//! no environment, filesystem, network, or updater access. serde_json rejects invalid UTF-8 and
//! malformed JSON Unicode; unlike the Python caller, this CLI requires string-valued fields.

use super::{Check, MAX_INPUT};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Read;

const INVALID_INPUT: &str = "invalid_public_build_input";

fn verify(value: &Value) -> Check<()> {
    let root = value.as_object().ok_or(INVALID_INPUT)?;
    let instance = root.get("instance").ok_or(INVALID_INPUT)?;
    let instance_fields = instance.as_object().ok_or(INVALID_INPUT)?;
    let key = instance_fields
        .get("publishableKey")
        .and_then(Value::as_str)
        .unwrap_or("");
    let url = instance_fields
        .get("publicUrl")
        .and_then(Value::as_str)
        .unwrap_or("");

    // Match updater.verify_public_build's configuration-first error precedence.
    if !key.starts_with("sb_publishable_") || !url.starts_with("https://") {
        return Err("invalid_instance_public_configuration");
    }

    if root.len() != 2 || instance_fields.len() != 2 {
        return Err(INVALID_INPUT);
    }
    let manifest = root
        .get("manifest")
        .and_then(Value::as_object)
        .ok_or(INVALID_INPUT)?;
    let build = manifest
        .get("publicBuild")
        .and_then(Value::as_object)
        .ok_or(INVALID_INPUT)?;
    if manifest.len() != 1 || build.len() != 2 {
        return Err(INVALID_INPUT);
    }
    let api_url = build
        .get("apiUrl")
        .and_then(Value::as_str)
        .ok_or(INVALID_INPUT)?;
    let key_hash = build
        .get("publishableKeySha256")
        .and_then(Value::as_str)
        .ok_or(INVALID_INPUT)?;
    if api_url != url
        || key_hash != luminovia_backend::hex::encode_lower(&Sha256::digest(key.as_bytes()))
    {
        return Err("release_public_configuration_mismatch");
    }
    Ok(())
}

pub(super) fn run<R: Read>(reader: R) -> Check<()> {
    let mut bytes = Vec::new();
    reader
        .take((MAX_INPUT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID_INPUT)?;
    if bytes.len() > MAX_INPUT {
        return Err(INVALID_INPUT);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID_INPUT)?;
    verify(&value)?;
    println!("{{\"valid\":true}}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn fixture(key: &str, url: &str, api_url: &str, hash: &str) -> Value {
        serde_json::json!({
            "instance": {"publishableKey": key, "publicUrl": url},
            "manifest": {"publicBuild": {"apiUrl": api_url, "publishableKeySha256": hash}}
        })
    }

    #[test]
    fn accepts_matching_public_build_and_hashes_utf8_key_bytes() {
        let value = fixture(
            "sb_publishable_ä🔑",
            "https://fictional.example/api",
            "https://fictional.example/api",
            "cb387fdcb9603a886bfa8fc30b8ea0db14496311ad4d6c5c59f1ac6d1b284bc0",
        );
        assert_eq!(verify(&value), Ok(()));
        assert_eq!(
            run(Cursor::new(serde_json::to_vec(&value).unwrap())),
            Ok(())
        );
    }

    #[test]
    fn rejects_url_or_key_hash_mismatch() {
        let mut value = fixture(
            "sb_publishable_fake",
            "https://a.example",
            "https://b.example",
            &luminovia_backend::hex::encode_lower(&Sha256::digest(b"sb_publishable_fake")),
        );
        assert_eq!(verify(&value), Err("release_public_configuration_mismatch"));
        value["manifest"]["publicBuild"]["apiUrl"] = serde_json::json!("https://a.example");
        value["manifest"]["publicBuild"]["publishableKeySha256"] =
            serde_json::json!("0".repeat(64));
        assert_eq!(verify(&value), Err("release_public_configuration_mismatch"));
    }

    #[test]
    fn invalid_instance_prefixes_precede_manifest_mismatches() {
        assert_eq!(
            verify(&fixture(
                "private-secret",
                "https://valid.example",
                "x",
                "x"
            )),
            Err("invalid_instance_public_configuration")
        );
        assert_eq!(
            verify(&fixture(
                "sb_publishable_fake",
                "http://unsafe.example",
                "x",
                "x"
            )),
            Err("invalid_instance_public_configuration")
        );
        let value = fixture(
            "private-secret",
            "http://unsafe.example",
            "different",
            "bad",
        );
        assert_eq!(verify(&value), Err("invalid_instance_public_configuration"));
        let missing_manifest = serde_json::json!({"instance": {
            "publishableKey": "private-secret", "publicUrl": "http://unsafe.example"
        }});
        assert_eq!(
            verify(&missing_manifest),
            Err("invalid_instance_public_configuration")
        );
        let mut value = fixture(
            "sb_publishable_fake",
            "https://ok.example",
            "https://ok.example",
            "0".repeat(64).as_str(),
        );
        value["manifest"]["publicBuild"] = serde_json::json!(null);
        assert_eq!(verify(&value), Err("invalid_public_build_input"));
    }

    #[test]
    fn rejects_malformed_input_and_keeps_existing_cli_modes() {
        assert_eq!(run(Cursor::new(b"not-json")), Err(INVALID_INPUT));
        let invalid_utf8 = [b'{', 0xff, b'}'];
        assert_eq!(run(Cursor::new(invalid_utf8)), Err(INVALID_INPUT));
        assert_eq!(
            super::super::run_with_args(&[], Cursor::new(b"{}")),
            Err("invalid_release_manifest")
        );
    }
}
