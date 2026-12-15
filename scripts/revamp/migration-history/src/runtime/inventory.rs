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

/// Older image evidence may precede later application migrations. Compare
/// its ordered rows with the start of the actual package, including paths.
/// Hash the original JSON field order after checking that it encodes those rows.
pub(super) fn prefix(proof: &Value, wire: Option<&str>, staged: &[Value]) -> bool {
    let (Some(entries), Some(wire)) = (
        proof.get("migrationInventory").and_then(Value::as_array),
        wire,
    ) else {
        return false;
    };
    if entries.is_empty()
        || !staged.starts_with(entries)
        || serde_json::from_str::<Vec<Value>>(wire).as_ref().ok() != Some(entries)
    {
        return false;
    }
    proof
        .get("migrationInventorySha256")
        .and_then(Value::as_str)
        == Some(migration_history::sha256(wire.as_bytes()).as_str())
}

/// A mixed build can ship either a complete history or just the tail
/// following the installed baseline. In both cases versions must advance.
pub(super) fn valid_rows(rows: &[Value], installed: bool) -> bool {
    let mut previous = if installed { PREFIX_THROUGH } else { "" };
    for entry in rows {
        let Some(version) = entry["path"]
            .as_str()
            .and_then(|path| path.strip_prefix("supabase/migrations/"))
            .and_then(|name| migration_history::migration_version(name).ok())
        else {
            return false;
        };
        if version <= previous
            || entry.as_object().is_none_or(|fields| fields.len() != 2)
            || !entry["sha256"].as_str().is_some_and(|s| {
                s.len() == 64
                    && s.bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            })
        {
            return false;
        }
        previous = version;
    }
    true
}
