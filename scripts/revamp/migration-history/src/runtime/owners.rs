//! Only attest native ownership after checking the actual non-browser inputs.
//! The compiled executables and rendered Compose file are staged separately.
use serde_json::{Value, json};
use std::io;

// Pin the embedded font and the complete distribution licence independently
// of the release commit. The builder hashes the isolated Cargo inputs.
const FONT: &str = "6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c";
const LICENSE: &str = "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";

#[path = "../../../../../backend/src/bin/common/native_inputs.rs"]
mod native_inputs;
use native_inputs::BOOTSTRAP;
const CATALOGUE_HASH: &str = "3c79fc6127c23a54554265a4fc993d6bd97d2bc2e837988f609e38b6e2f72478";

pub(super) fn verified(
    input: &serde_json::Map<String, Value>,
    standalone: bool,
) -> io::Result<Value> {
    let invalid = || io::Error::other("unexpected backend input in native package");
    if input.get("pdfFontSha256").and_then(Value::as_str) != Some(FONT)
        || input.get("pdfLicenseSha256").and_then(Value::as_str) != Some(LICENSE)
    {
        return Err(io::Error::other("unreviewed native PDF font or licence"));
    }
    let paths = input
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    native_inputs::validate(
        paths.iter().map(|p| p.as_str().unwrap_or_default()),
        Some(standalone),
    )
    .map_err(io::Error::other)?;
    declarations(if standalone { 5 } else { 4 })
}

pub(crate) fn declarations(schema: u64) -> io::Result<Value> {
    if !matches!(schema, 1 | 2 | 4 | 5) {
        return Err(io::Error::other("unknown release schema"));
    }
    let mut expected = json!({"schemaVersion":schema});
    if schema >= 2 {
        expected["deliveryOwner"] = json!("native-delivery-v1");
    }
    if schema >= 4 {
        expected["functionOwner"] = json!("native-functions-v1");
        expected["relayOwner"] = json!("native-relay-v1");
    }
    if schema == 5 {
        expected["composeOwner"] = json!("native-compose-v1");
    }
    Ok(expected)
}

pub(super) fn database(input: &serde_json::Map<String, Value>) -> io::Result<()> {
    let invalid = || io::Error::other("missing database file inventory");
    let bootstrap = input
        .get("bootstrap")
        .and_then(Value::as_object)
        .ok_or_else(invalid)?;
    if input.get("catalogueSha256").and_then(Value::as_str) != Some(CATALOGUE_HASH)
        || bootstrap.len() != BOOTSTRAP.len()
        || BOOTSTRAP
            .iter()
            .any(|(file, pin)| bootstrap.get(*file).and_then(Value::as_str) != Some(*pin))
    {
        return Err(io::Error::other(
            "unreviewed Supabase initialization scripts",
        ));
    }
    Ok(())
}
pub(super) fn storage_paths<'a>(paths: impl Iterator<Item = &'a str>) -> io::Result<()> {
    native_inputs::storage_paths(paths)
        .map(|_| ())
        .map_err(io::Error::other)
}
