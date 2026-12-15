//! Only attest native ownership after checking the actual non-browser inputs.
//! The compiled executables and rendered Compose file are staged separately.
use serde_json::{Value, json};
use std::{collections::BTreeSet, io};

// Pin the embedded font and the complete distribution licence independently
// of the release commit. The builder hashes the isolated Cargo inputs.
const FONT: &str = "6038a160b491e121c1f12c7bccb4a9c8730296e3adc1086a059404ed84b7451c";
const LICENSE: &str = "7a083b136e64d064794c3419751e5c7dd10d2f64c108fe5ba161eae5e5958a93";

// These are the seven upstream Supabase initialization mounts in Compose.
// A change to a mount requires review with its upstream source.
const CATALOGUE: &str = "deploy/hostinger/backups/database-summary.sql";
const CATALOGUE_HASH: &str = "3c79fc6127c23a54554265a4fc993d6bd97d2bc2e837988f609e38b6e2f72478";
const DB: &str = "deploy/hostinger/supabase/upstream/volumes/db/";
const BOOTSTRAP: &[(&str, &str)] = &[
    (
        "_supabase.sql",
        "9dce462adc04137d6afabcf28efa60a6c355270a4b32d7af58891ac4eb964c5f",
    ),
    (
        "jwt.sql",
        "c1d3f5c01e44646c2e533c5a1c111821cc49cb5a4c2534e08cddad61d8fb0339",
    ),
    (
        "logs.sql",
        "f0463ce5030907acef49326d2bffd36002df0718035071be7c99bd7fc897c63d",
    ),
    (
        "pooler.sql",
        "df97ebe148d94cfb92a5e37ebf972dfd496be195f0915ecf14396b2cf50efecb",
    ),
    (
        "realtime.sql",
        "7e9e442e7fc4dae05544c07b67bede37a00d84644304dfce4d937134cb4c8f88",
    ),
    (
        "roles.sql",
        "3ad717b225daa38aa982da26750f35641eb404e1eb5e69a763c22236ab96c1b2",
    ),
    (
        "webhooks.sql",
        "05a61316b899374253891cbba66ce073d9273f33983c3f47961eda3aa26c2823",
    ),
];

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
    let paths = input.get("paths").ok_or_else(invalid)?;
    let mut files = BTreeSet::new();
    for item in paths.as_array().ok_or_else(invalid)? {
        let path = item.as_str().ok_or_else(invalid)?;
        if path.is_empty()
            || !files.insert(path)
            || match path.strip_prefix(DB) {
                Some(file) => !bootstrap.contains_key(file),
                None if path == CATALOGUE => false,
                None => path.rsplit_once('.').is_some_and(|(_, ext)| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "sql" | "psql" | "plpgsql"
                    )
                }),
            }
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
    if bootstrap
        .keys()
        .any(|file| !files.contains(format!("{DB}{file}").as_str()))
    {
        return Err(io::Error::other("missing Supabase initialization script"));
    }
    for required in [
        CATALOGUE,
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
