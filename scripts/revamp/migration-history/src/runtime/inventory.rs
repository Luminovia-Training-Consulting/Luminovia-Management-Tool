use serde_json::Value;

const PREFIX_COUNT: usize = 784;
pub(super) const PREFIX_THROUGH: &str = "20261213161000";
const PREFIX_SHA256: &str = "c2024add8f4ad4d00782487dba8aa62aadd6a9ec53df74dedc50f05004b71110";
const INVENTORY_SHA256: &str = "0fb36a6501960888456504782d5cae634b06ce7127e0a1099ab7e91bbe2c3f3b";

pub(super) fn receipt() -> Value {
    serde_json::json!({"count": PREFIX_COUNT, "through": PREFIX_THROUGH, "sha256": PREFIX_SHA256})
}

pub(super) fn baseline(input: &Value) -> bool {
    input == &receipt()
}

pub(super) fn matches(proof: &Value, wire: Option<&str>) -> bool {
    proof
        .get("migrationInventorySha256")
        .and_then(Value::as_str)
        == Some(INVENTORY_SHA256)
        && wire.is_some_and(|text| reviewed(&proof["migrationInventory"], text.as_bytes()))
}

// Authenticate the original order of fields as well as the ordered path/hash
// pairs. The controller's version-only digest uses a different key order.
fn reviewed(inventory: &Value, wire: &[u8]) -> bool {
    if migration_history::sha256(wire) != INVENTORY_SHA256 {
        return false;
    }
    let Some(entries) = inventory.as_array() else {
        return false;
    };
    if entries.len() != PREFIX_COUNT || serde_json::to_vec(entries).ok().as_deref() != Some(wire) {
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
    migration_history::sha256(&encoded_rows) == PREFIX_SHA256
}

/// A partial proof is a valid reason to require the original archive. It
/// cannot authorize the metadata-only path. Invalid transport is an error.
pub(crate) fn release_prefix() -> std::io::Result<()> {
    use std::io::{self, Read};
    const LIMIT: u64 = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    io::stdin().lock().take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::other("oversized release inventory"));
    }
    let entries: Value = serde_json::from_slice(&bytes)?;
    let installed = reviewed(&entries, &bytes).then(receipt);
    serde_json::to_writer(
        io::stdout().lock(),
        &serde_json::json!({"installed":installed}),
    )?;
    Ok(())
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

/// A fresh PostgreSQL image promotion must cover the entire candidate.
/// Accept the sender's JSON field order for structural checks, but bind
/// promotions to the exact path-first bytes generated for the candidate.
pub(super) fn validate_fresh(
    proof: &Value,
    wire: &str,
    expected: Option<&[Value]>,
    installed: bool,
) -> std::io::Result<()> {
    let invalid = || {
        std::io::Error::other(
            "PG proof requires an exact sorted migration inventory bound to its digest.",
        )
    };
    let rows = proof
        .get("migrationInventory")
        .and_then(Value::as_array)
        .filter(|rows| (1..=10_000).contains(&rows.len()))
        .ok_or_else(invalid)?;
    if !valid_rows(rows, false)
        || proof
            .get("migrationInventorySha256")
            .and_then(Value::as_str)
            != Some(migration_history::sha256(wire.as_bytes()).as_str())
    {
        return Err(invalid());
    }

    // Only unescaped ASCII paths and hex digests survive valid_rows.
    // Reordering the two keys preserves length. Extra keys, duplicate
    // occurrences, padding and escapes cannot be JSON.stringify output.
    let canonical = serde_json::to_string(rows)?;
    if canonical != wire
        && (canonical.len() != wire.len()
            || serde_json::from_str::<Vec<Value>>(wire).as_ref().ok() != Some(rows))
    {
        return Err(invalid());
    }
    let complete = match (expected, installed) {
        (None, false) => true,
        (None, true) => matches(proof, Some(wire)),
        (Some(candidate), false) => candidate == rows.as_slice() && canonical == wire,
        (Some(_), true) => false,
    };
    if !complete {
        return Err(std::io::Error::other(
            "PG proof migration sources differ from the candidate.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn partial_wire_cannot_be_used_as_installed_evidence() {
        let wire = r#"[{"path":"supabase/migrations/20261115111133_fixture.sql","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]"#;
        let entries: Value = serde_json::from_str(wire).unwrap();
        let proof = json!({
            "migrationInventory": entries,
            "migrationInventorySha256": migration_history::sha256(wire.as_bytes())
        });
        let staged = entries.as_array().unwrap();
        assert!(valid_rows(staged, false));
        assert!(prefix(&proof, Some(wire), staged));
        assert!(!matches(&proof, Some(wire)));
        assert!(!reviewed(&entries, wire.as_bytes()));
        assert!(!valid_rows(staged, true));
        assert!(!prefix(&proof, Some("[]"), staged));
    }

    #[test]
    fn installed_receipt_requires_the_exact_pinned_shape() {
        let mut installed = receipt();
        assert!(baseline(&installed));
        installed["extra"] = json!(true);
        assert!(!baseline(&installed));
        assert!(!baseline(&Value::Null));
    }

    fn fresh_proof(rows: &Value, wire: &str) -> Value {
        json!({
            "migrationInventory": rows,
            "migrationInventorySha256": migration_history::sha256(wire.as_bytes())
        })
    }

    #[test]
    fn fresh_image_requires_every_candidate_row() {
        let candidate = [
            json!({"path":"supabase/migrations/20261115111133_first.sql","sha256":"a".repeat(64)}),
            json!({"path":"supabase/migrations/20261116111133_next.sql","sha256":"b".repeat(64)}),
        ];
        let rows = json!([candidate[0]]);
        let wire = rows.to_string();
        let proof = fresh_proof(&rows, &wire);
        validate_fresh(&proof, &wire, None, false).unwrap();
        validate_fresh(&proof, &wire, Some(&candidate[..1]), false).unwrap();
        assert!(prefix(&proof, Some(&wire), &candidate));
        assert_eq!(
            validate_fresh(&proof, &wire, Some(&candidate), false)
                .unwrap_err()
                .to_string(),
            "PG proof migration sources differ from the candidate."
        );
        assert!(validate_fresh(&proof, &wire, None, true).is_err());
        assert!(validate_fresh(&proof, &wire, Some(&candidate[..1]), true).is_err());
    }

    #[test]
    fn structural_proof_hashes_original_json_and_rejects_malformed_rows() {
        let wire = r#"[{"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","path":"supabase/migrations/20261115111133_first.sql"}]"#;
        let rows: Value = serde_json::from_str(wire).unwrap();
        let proof = fresh_proof(&rows, wire);
        validate_fresh(&proof, wire, None, false).unwrap();
        assert!(validate_fresh(&proof, &rows.to_string(), None, false).is_err());
        assert!(validate_fresh(&proof, wire, Some(rows.as_array().unwrap()), false).is_err());
        let altered = wire.replace("first.sql", "other.sql");
        assert!(validate_fresh(&fresh_proof(&rows, &altered), &altered, None, false).is_err());
        for malformed in [
            Value::Null,
            json!([]),
            json!([rows[0], rows[0]]),
            json!([{"path":"../private.sql","sha256":"a".repeat(64)}]),
            json!([{"path":rows[0]["path"],"sha256":"A".repeat(64)}]),
            json!([{"path":rows[0]["path"],"sha256":"a".repeat(64),"extra":true}]),
        ] {
            let encoded = malformed.to_string();
            assert_eq!(
                validate_fresh(&fresh_proof(&malformed, &encoded), &encoded, None, false)
                    .unwrap_err()
                    .to_string(),
                "PG proof requires an exact sorted migration inventory bound to its digest."
            );
        }
    }
}
