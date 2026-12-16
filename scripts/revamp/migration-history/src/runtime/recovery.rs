//! Verify the evidence from an authenticated complete set. Never take image
//! approval from a matching major version or from a catalog filename alone.
use super::{inventory, proof};
use migration_history::sha256;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, Read},
};

const SOURCE: &str = "opt/luminovia-portal/source/";
const PROOF: &str = "deploy/hostinger/selfhost/postgres-candidate-proof.json";
const MAX_INVENTORY: u64 = 4 << 20;
fn invalid() -> io::Error {
    io::Error::other("invalid recovery evidence")
}

fn inventory_rows(value: &Value) -> Option<&[Value]> {
    let rows = value.as_array()?;
    ((1..=10000).contains(&rows.len()) && inventory::valid_rows(rows, false)).then_some(rows)
}

fn digest_id(id: &str) -> bool {
    id.strip_prefix("sha256:").is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

fn valid(input: &Value) -> Option<()> {
    let image = input["image"].as_str()?;
    let evidence = &input["evidence"];
    let proof_text = evidence["proofText"].as_str()?;
    if input["format"] != "luminovia-complete-backup-v1"
        || input["catalogImage"] != image
        || evidence["format"] != "luminovia-installed-postgres-recovery-proof-v1"
        || evidence["proofPath"] != format!("{SOURCE}{PROOF}")
        || proof_text.len() > 1 << 20
        || evidence["proofSha256"] != sha256(proof_text.as_bytes())
    {
        return None;
    }
    let document: Value = serde_json::from_str(proof_text).ok()?;
    proof::validate_metadata(&document).ok()?;
    inventory::validate_fresh(&document, input["wire"].as_str()?, None, false).ok()?;
    let applied = inventory_rows(&evidence["appliedMigrationInventory"])?;
    if document["targetImage"] != image
        || !applied.starts_with(document["migrationInventory"].as_array()?)
    {
        return None;
    }
    // One lookup per applied file, even for large recovery sets.
    let mut files = BTreeMap::new();
    for file in input["files"].as_array()? {
        let path = file["path"].as_str()?.strip_prefix(SOURCE)?;
        if file["type"] != "file" || files.insert(path, file).is_some() {
            return None;
        }
    }
    let saved = files.get(PROOF)?;
    if saved["sha256"] != evidence["proofSha256"]
        || saved["bytes"].as_u64()? != proof_text.len() as u64
    {
        return None;
    }
    for entry in applied {
        if files.get(entry["path"].as_str()?)?["sha256"] != entry["sha256"] {
            return None;
        }
    }
    let [db] = input["databases"].as_array()?.as_slice() else {
        return None;
    };
    let id = db["id"].as_str()?;
    if db["name"] != "/luminovia-supabase-db-1"
        || db["image"] != image
        || db["running"] != true
        || db["project"] != "luminovia-supabase"
        || db["service"] != "db"
        || !digest_id(id)
    {
        return None;
    }
    let [installed] = input["images"].as_array()?.as_slice() else {
        return None;
    };
    let expected = format!("supabase/postgres@{}", image.split_once('@')?.1);
    (installed["id"] == id
        && installed["digests"]
            .as_array()?
            .iter()
            .any(|d| d == &expected))
    .then_some(())
}

pub(crate) fn check_image() -> io::Result<()> {
    const LIMIT: u64 = 16 << 20;
    let mut bytes = Vec::new();
    io::stdin().lock().take(LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(invalid());
    }
    let input = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    valid(&input).ok_or_else(invalid)?;
    println!("verified");
    Ok(())
}

fn read_line(reader: &mut impl BufRead, buf: &mut Vec<u8>, limit: u64) -> io::Result<()> {
    buf.clear();
    reader.take(limit).read_until(b'\n', buf)?;
    if buf.pop() != Some(b'\n') {
        return Err(invalid());
    }
    Ok(())
}

// The first line is the expected inventory. The remaining lines come from
// the isolated database. Check order, cardinality and bytes before success.
pub(crate) fn journal(mut reader: impl BufRead) -> io::Result<usize> {
    let mut buf = Vec::new();
    read_line(&mut reader, &mut buf, MAX_INVENTORY)?;
    let inventory = serde_json::from_slice(&buf).map_err(|_| invalid())?;
    let expected = inventory_rows(&inventory).ok_or_else(invalid)?;
    let mut remaining = 80u64 << 20;
    for entry in expected {
        read_line(&mut reader, &mut buf, remaining)?;
        remaining -= buf.len() as u64 + 1;
        let row: Value = serde_json::from_slice(&buf).map_err(|_| invalid())?;
        let [Value::String(source)] = row["statements"].as_array().ok_or_else(invalid)?.as_slice()
        else {
            return Err(invalid());
        };
        let version = entry["path"]
            .as_str()
            .and_then(|path| path.strip_prefix("supabase/migrations/"))
            .and_then(|name| name.get(..14))
            .ok_or_else(invalid)?;
        if row["version"] != version || entry["sha256"] != sha256(source.as_bytes()) {
            return Err(invalid());
        }
    }
    if !reader.fill_buf()?.is_empty() {
        return Err(invalid());
    }
    Ok(expected.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn exact_journal_has_one_statement_per_version_and_no_trailing_rows() {
        let src = "select 'ä';\r\n";
        let expected = json!([{"path":"supabase/migrations/20260101000000_first.sql","sha256":sha256(src.as_bytes())}]);
        let row = json!({"version":"20260101000000","statements":[src]});
        let check = |data: &str| journal(format!("{expected}\n{data}").as_bytes());
        assert_eq!(check(&format!("{row}\n")).unwrap(), 1);
        for bad in [
            String::new(),
            row.to_string(),
            format!("{row}\n{row}\n"),
            format!(
                "{}\n",
                json!({"version":"20260101000000","statements":[src,""]})
            ),
            format!(
                "{}\n",
                json!({"version":"20260101000000","statements":[src.trim()]})
            ),
            format!(
                "{}\n",
                json!({"version":"20260101000001","statements":[src]})
            ),
        ] {
            assert!(check(&bad).is_err());
        }
    }

    #[test]
    fn duplicate_versions_and_untrusted_paths_never_form_a_witness() {
        let row =
            json!({"path":"supabase/migrations/20260101000000_first.sql","sha256":"a".repeat(64)});
        let second =
            json!({"path":"supabase/migrations/20260101000000_second.sql","sha256":"b".repeat(64)});
        assert!(inventory_rows(&json!([row, second])).is_none());
        assert!(
            inventory_rows(
                &json!([{"path":"../20260101000000_first.sql","sha256":"a".repeat(64)}])
            )
            .is_none()
        );
        assert!(inventory_rows(&json!([])).is_none());
    }
}
