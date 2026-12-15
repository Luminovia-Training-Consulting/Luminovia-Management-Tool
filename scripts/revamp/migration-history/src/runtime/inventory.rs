use serde_json::Value;

const PREFIX_COUNT: usize = 784;
const PREFIX_THROUGH: &str = "20261213161000";
const PREFIX_SHA256: &str = "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110";
const INVENTORY_SHA256: &str = "0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b";

pub(super) fn baseline(input: &Value) -> bool {
    input
        == &serde_json::json!({"count": PREFIX_COUNT, "through": PREFIX_THROUGH, "sha256": PREFIX_SHA256})
}

pub(super) fn matches(proof: &Value, wire: Option<&str>) -> bool {
    let Some(entries) = proof.get("migrationInventory").and_then(Value::as_array) else {
        return false;
    };
    if entries.len() != PREFIX_COUNT {
        return false;
    }
    let Some(encoded) = serde_json::to_vec(entries).ok() else {
        return false;
    };
    if wire.map(str::as_bytes) != Some(encoded.as_slice())
        || migration_history::sha256(&encoded) != INVENTORY_SHA256
    {
        return false;
    }

    let mut rows = Vec::with_capacity(entries.len());
    let mut previous = "";
    for entry in entries {
        let Some(path) = entry.get("path").and_then(Value::as_str) else {
            return false;
        };
        let Some(hash) = entry.get("sha256").and_then(Value::as_str) else {
            return false;
        };
        let Some(name) = path.strip_prefix("supabase/migrations/") else {
            return false;
        };
        let Some(version) = name.get(..14) else {
            return false;
        };
        if version.len() != 14
            || !version.bytes().all(|c| c.is_ascii_digit())
            || version <= previous
        {
            return false;
        }
        previous = version;
        rows.push(serde_json::json!({"sha256":hash,"version":version}));
    }
    if previous != PREFIX_THROUGH {
        return false;
    }
    let Ok(encoded_rows) = serde_json::to_vec(&rows) else {
        return false;
    };
    if migration_history::sha256(&encoded_rows) != PREFIX_SHA256 {
        return false;
    }
    proof
        .get("migrationInventorySha256")
        .and_then(Value::as_str)
        == Some(INVENTORY_SHA256)
}
