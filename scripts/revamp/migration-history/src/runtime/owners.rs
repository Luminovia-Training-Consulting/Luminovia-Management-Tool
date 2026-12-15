//! Only attest native ownership after checking the actual non-browser inputs.
//! The compiled executables and rendered Compose file are staged separately.
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

// Pin the embedded font and the complete distribution licence independently
// of the release commit. The builder hashes the isolated Cargo inputs.
const FONT: &str = "6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c";
const LICENSE: &str = "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";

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
    let paths = input.get("paths").ok_or_else(invalid)?;
    let mut files = BTreeSet::new();
    for item in paths.as_array().ok_or_else(invalid)? {
        let path = item.as_str().ok_or_else(invalid)?;
        if path.is_empty()
            || !files.insert(path)
            || path.rsplit_once('.').is_some_and(|(_, ext)| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "js" | "cjs" | "mjs" | "jsx" | "ts" | "cts" | "mts" | "tsx"
                )
            })
            || path.starts_with("deploy/hostinger/selfhost/runtime/")
            || path.starts_with("deploy/hostinger/supabase/upstream/volumes/functions/")
            || path.starts_with("supabase/")
            || matches!(
                path,
                "scripts/mail-relay.py" | "deploy/hostinger/notification-mail/worker.py"
            )
        {
            return Err(invalid());
        }
    }
    for required in [
        "deploy/hostinger/licenses/DejaVu/LICENSE-DejaVu.txt",
        "deploy/hostinger/licenses/DejaVu/README.md",
        "deploy/hostinger/selfhost/compose.native.yml",
        "deploy/hostinger/selfhost/envoy/cds.native.yaml",
        "deploy/hostinger/finance/native-mail-admin.yml",
        "deploy/hostinger/Caddyfile",
        "deploy/hostinger/compose.yml",
    ] {
        if !files.contains(required) {
            return Err(io::Error::other("incomplete native runtime inputs"));
        }
    }
    if files.contains("deploy/hostinger/finance/native-compose.yml") == standalone {
        return Err(invalid());
    }
    let mut owners = json!({
        "schemaVersion":if standalone {5} else {4},
        "functionOwner":"native-functions-v1",
        "relayOwner":"native-relay-v1",
        "deliveryOwner":"native-delivery-v1"
    });
    if standalone {
        owners["composeOwner"] = json!("native-compose-v1");
    }
    Ok(owners)
}
