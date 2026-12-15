//! Only attest native ownership after checking the actual non-browser inputs.
//! The compiled executables and rendered Compose file are staged separately.
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

pub(super) fn verified(paths: &Value, standalone: bool) -> io::Result<Value> {
    let invalid = || io::Error::other("unexpected backend input in native package");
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
            || path.starts_with("supabase/migrations/")
            || path == "supabase/migration-history.gz"
            || matches!(
                path,
                "scripts/mail-relay.py" | "deploy/hostinger/notification-mail/worker.py"
            )
        {
            return Err(invalid());
        }
        if let Some(asset) = path.strip_prefix("supabase/functions/")
            && !matches!(
                asset,
                "course-documents/assets/DejaVuSans.ttf"
                    | "course-documents/assets/LICENSE-DejaVu.txt"
                    | "course-documents/assets/README.md"
            )
        {
            return Err(invalid());
        }
    }
    for required in [
        "supabase/functions/course-documents/assets/DejaVuSans.ttf",
        "supabase/functions/course-documents/assets/LICENSE-DejaVu.txt",
        "supabase/functions/course-documents/assets/README.md",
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
