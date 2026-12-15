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

fn sha(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        text.len() == 40
            && text
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn postgres_image(value: &Value) -> bool {
    value.as_str().is_some_and(super::images::postgres_image)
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

    let validation = proof.get("validation");
    let valid = proof.get("schemaVersion").and_then(Value::as_i64) == Some(1)
        && proof.get("postgresMajor").and_then(Value::as_i64) == Some(17)
        && boolean(proof, "requiresLiveDataPreflight")
        && proof.get("sourceCommit").is_some_and(sha)
        && proof.get("sourceImage").is_some_and(postgres_image)
        && proof.get("targetImage").is_some_and(postgres_image)
        && proof.get("sourceImage") != proof.get("targetImage")
        && proof.get("targetImage").and_then(Value::as_str) == Some(database)
        && match staged {
            Some(rows) => super::inventory::prefix(proof, wire, rows),
            None => super::inventory::matches(proof, wire),
        }
        && validation
            .and_then(|value| value.get("kind"))
            .and_then(Value::as_str)
            == Some("isolated-selfhost-upgrade-fixture")
        && [
            "passed",
            "migrationSourcesExact",
            "existingCredentialsAndFileExact",
            "roleAndMembershipExact",
        ]
        .iter()
        .all(|field| validation.is_some_and(|value| boolean(value, field)));

    if valid { Ok(true) } else { Err(invalid()) }
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "database image lacks matching completed compatibility evidence",
    )
}
