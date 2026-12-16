//! Fresh image evidence is stricter than a historical release proof. Only
//! compare operator-provided facts. No filesystem, database or network access.
use super::{inventory, proof};
use serde_json::Value;
use std::io::{self, Read};

const MAX_INPUT: u64 = 16 * 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::other("Invalid PostgreSQL candidate input.")
}

fn validate(scope: &str, data: &Value) -> io::Result<()> {
    let proof = data.get("proof").ok_or_else(invalid)?;
    let wire = data
        .get("inventoryWire")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let (expected, installed) = match (scope, data.get("expected")) {
        ("structure", None) => (None, false),
        ("installed", None) => (None, true),
        ("candidate", Some(Value::Array(rows))) => (Some(rows.as_slice()), false),
        _ => return Err(invalid()),
    };
    proof::validate_metadata(proof)?;
    inventory::validate_fresh(proof, wire, expected, installed)
}

pub(crate) fn check(scope: &str) -> io::Result<()> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(invalid());
    }
    let input = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    validate(scope, &input)?;
    println!("verified:{scope}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn explicit_scope_prevents_incomplete_inventory_checks() {
        let rows = json!([{"path":"supabase/migrations/20261115111133_fixture.sql","sha256":"a".repeat(64)}]);
        let wire = rows.to_string();
        let mut input = json!({
            "inventoryWire": wire,
            "proof":{
                "schemaVersion":1,"postgresMajor":17,"requiresLiveDataPreflight":true,
                "sourceCommit":"d".repeat(40),
                "sourceImage":format!("supabase/postgres:17.1.0.000@sha256:{}", "a".repeat(64)),
                "targetImage":format!("supabase/postgres:17.2.0.000@sha256:{}", "b".repeat(64)),
                "migrationInventory":rows,
                "migrationInventorySha256":migration_history::sha256(wire.as_bytes()),
                "validation":{"kind":"isolated-selfhost-upgrade-fixture","passed":true,
                   "migrationSourcesExact":true,"existingCredentialsAndFileExact":true,"roleAndMembershipExact":true}
            }
        });
        validate("structure", &input).unwrap();
        for scope in ["", "mixed", "candidate", "installed"] {
            assert!(validate(scope, &input).is_err());
        }
        input["expected"] = rows;
        validate("candidate", &input).unwrap();
        assert!(validate("structure", &input).is_err());
        assert!(validate("installed", &input).is_err());
        input["expected"] = Value::Null;
        assert!(validate("candidate", &input).is_err());
    }
}
