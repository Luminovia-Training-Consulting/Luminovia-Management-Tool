use serde_json::Value;
use std::io;

const REQUIRED_PROVENANCE: [&str; 4] = [
    "candidateRestorePassed",
    "migrationSourcesExact",
    "roleAndMembershipExact",
    "persistentFilesExact",
];

fn boolean(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

fn hex(value: &Value, length: usize) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == length
            && text
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

// Daily promotion needs specific rejection reasons. Release packaging maps
// every failure back to its existing compatibility-evidence error. Callers
// still need to bind the inventory digest to the actual ordered input bytes.
pub(super) fn validate_metadata(proof: &Value) -> io::Result<()> {
    let bad = |message: &'static str| io::Error::new(io::ErrorKind::InvalidData, message);
    if proof["schemaVersion"].as_u64() != Some(1)
        || proof["postgresMajor"].as_u64() != Some(17)
        || !boolean(proof, "requiresLiveDataPreflight")
        || !hex(&proof["sourceCommit"], 40)
        || !hex(&proof["migrationInventorySha256"], 64)
    {
        return Err(bad("Invalid generated PG proof identity."));
    }
    for key in ["sourceImage", "targetImage"] {
        if !proof[key]
            .as_str()
            .is_some_and(super::images::postgres_image)
        {
            return Err(bad(
                "PG proof must describe same-major immutable production images.",
            ));
        }
    }
    let validation = &proof["validation"];
    if proof["sourceImage"] == proof["targetImage"]
        || validation["kind"].as_str() != Some("isolated-selfhost-upgrade-fixture")
    {
        return Err(bad(
            "PG proof must describe distinct images and an isolated self-host upgrade fixture.",
        ));
    }
    for key in [
        "passed",
        "migrationSourcesExact",
        "existingCredentialsAndFileExact",
        "roleAndMembershipExact",
    ] {
        if !boolean(validation, key) {
            return Err(bad("PG proof lacks completed retained-data checks."));
        }
    }
    Ok(())
}

pub(super) fn approved(
    database: &str,
    provenance: &Value,
    proof: Option<&Value>,
    wire: Option<&str>,
    staged: Option<&[Value]>,
) -> io::Result<bool> {
    let manual = provenance.get("schemaVersion").and_then(Value::as_i64) == Some(1)
        && boolean(provenance, "reviewed")
        && provenance.get("targetImage").and_then(Value::as_str) == Some(database)
        && provenance
            .get("validation")
            .is_some_and(|validation| boolean(validation, "helperSelfTestPassed"))
        && REQUIRED_PROVENANCE
            .iter()
            .all(|field| boolean(provenance, field));

    let Some(proof) = proof else {
        return if manual { Ok(false) } else { Err(invalid()) };
    };

    validate_metadata(proof).map_err(|_| invalid())?;
    let valid = proof["targetImage"].as_str() == Some(database)
        && match staged {
            Some(rows) => super::inventory::prefix(proof, wire, rows),
            None => super::inventory::matches(proof, wire),
        };

    if valid { Ok(true) } else { Err(invalid()) }
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "database image lacks matching completed compatibility evidence",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn metadata() -> Value {
        json!({
            "schemaVersion": 1,
            "postgresMajor": 17,
            "requiresLiveDataPreflight": true,
            "sourceCommit": "a".repeat(40),
            "migrationInventorySha256": "b".repeat(64),
            "sourceImage": format!("supabase/postgres:17.11.0.019@sha256:{}", "a".repeat(64)),
            "targetImage": format!("supabase/postgres:17.12.0.000@sha256:{}", "b".repeat(64)),
            "validation": {
                "kind": "isolated-selfhost-upgrade-fixture",
                "passed": true,
                "migrationSourcesExact": true,
                "existingCredentialsAndFileExact": true,
                "roleAndMembershipExact": true,
            }
        })
    }

    #[test]
    fn identity_and_image_failures_keep_distinct_diagnostics() {
        let good = metadata();
        validate_metadata(&good).unwrap();
        for (key, bad) in [
            ("schemaVersion", json!("1")),
            ("postgresMajor", json!(18)),
            ("requiresLiveDataPreflight", json!(1)),
            ("sourceCommit", json!("A".repeat(40))),
            ("migrationInventorySha256", json!("b".repeat(63))),
        ] {
            let mut proof = good.clone();
            proof[key] = bad;
            assert_eq!(
                validate_metadata(&proof).unwrap_err().to_string(),
                "Invalid generated PG proof identity."
            );
        }
        for key in ["sourceImage", "targetImage"] {
            let mut proof = good.clone();
            proof[key] = json!("supabase/postgres:latest");
            assert_eq!(
                validate_metadata(&proof).unwrap_err().to_string(),
                "PG proof must describe same-major immutable production images."
            );
        }
    }

    #[test]
    fn no_upgrade_without_distinct_images_and_all_acceptance_checks() {
        let mut same = metadata();
        same["sourceImage"] = same["targetImage"].clone();
        assert!(validate_metadata(&same).is_err());
        let mut fresh = metadata();
        fresh["validation"]["kind"] = json!("fresh-install-only");
        assert!(validate_metadata(&fresh).is_err());
        for key in [
            "passed",
            "migrationSourcesExact",
            "existingCredentialsAndFileExact",
            "roleAndMembershipExact",
        ] {
            let mut proof = metadata();
            proof["validation"][key] = json!("true");
            assert_eq!(
                validate_metadata(&proof).unwrap_err().to_string(),
                "PG proof lacks completed retained-data checks."
            );
        }
    }

    #[test]
    fn metadata_alone_never_approves_a_package() {
        let proof = metadata();
        for candidate in [&proof, &Value::Null] {
            let err = approved(
                proof["targetImage"].as_str().unwrap(),
                &Value::Null,
                Some(candidate),
                None,
                None,
            )
            .unwrap_err();
            assert_eq!(err.to_string(), invalid().to_string());
        }
    }
}
