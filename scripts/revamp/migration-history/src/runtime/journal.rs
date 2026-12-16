//! Validate journal entries before replay, and prove full coverage afterwards.
//! Input is in database version order. Never sort away a gap or duplicate.
use serde_json::Value;
use std::io::{self, Read};

const MAX_INPUT: u64 = 80 << 20;
fn invalid() -> io::Error {
    io::Error::other("Invalid migration journal")
}

fn valid_count(expected: usize, actual: usize, complete: bool) -> bool {
    (1..=4096).contains(&expected) && actual <= expected && (!complete || actual == expected)
}

fn recorded_source<'a>(record: &'a Value, filename: &str) -> Option<&'a str> {
    let (version, name) = filename.strip_suffix(".sql")?.split_once('_')?;
    let [Value::String(source)] = record["statements"].as_array()?.as_slice() else {
        return None;
    };
    (record.as_object()?.len() == 3 && record["version"] == version && record["name"] == name)
        .then_some(source.as_str())
}

fn verified(mode: &str, data: &Value) -> Option<usize> {
    let expected = data.get("expected")?.as_array()?;
    let records = data.get("records")?.as_array()?;
    let complete = match mode {
        "prefix" => false,
        "complete" => true,
        _ => return None,
    };
    if !valid_count(expected.len(), records.len(), complete)
        || !super::inventory::valid_rows(expected, false)
    {
        return None;
    }
    for (record, row) in records.iter().zip(expected) {
        let path = row["path"].as_str()?.strip_prefix("supabase/migrations/")?;
        let source = recorded_source(record, path)?;
        if row["sha256"] != migration_history::sha256(source.as_bytes()) {
            return None;
        }
    }
    Some(records.len())
}

/// The Academy session already owns the validated snapshot. Compare source
/// bytes directly instead of hashing and serializing a second inventory.
pub(crate) fn verify_academy(
    history: &migration_history::History,
    journal: &str,
    complete: bool,
) -> io::Result<usize> {
    if journal.len() as u64 > MAX_INPUT {
        return Err(invalid());
    }
    let records: Vec<Value> = serde_json::from_str(journal).map_err(|_| invalid())?;
    if !valid_count(history.count(), records.len(), complete) {
        return Err(invalid());
    }
    for (record, (filename, source)) in records.iter().zip(history.academy_sources()) {
        if recorded_source(record, filename) != Some(source) {
            return Err(invalid());
        }
    }
    Ok(records.len())
}

pub(crate) fn check(mode: &str) -> io::Result<()> {
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(invalid());
    }
    let data = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    let count = verified(mode, &data).ok_or_else(invalid)?;
    println!("verified:{mode}:{count}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn academy_checks_exact_snapshot_before_and_after_replay() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let source = "Grüße\r\n";
        for day in [1, 2] {
            std::fs::write(
                root.path().join(format!("2026010{day}000000_a_b.sql")),
                source,
            )?;
        }
        let history = migration_history::History::from_directory(root.path())?;
        let first = json!({"version":"20260101000000","name":"a_b","statements":[source]});
        let second = json!({"version":"20260102000000","name":"a_b","statements":[source]});
        let verify = |rows: Value, complete| verify_academy(&history, &rows.to_string(), complete);
        assert_eq!(verify(json!([]), false)?, 0);
        assert_eq!(verify(json!([first]), false)?, 1);
        assert!(verify(json!([first]), true).is_err());
        assert_eq!(verify(json!([first, second]), true)?, 2);
        for rows in [
            json!(null),
            json!([second]),
            json!([first, first]),
            json!([first, second, second]),
            json!([{"version":"20260101000000","name":"a_b","statements":["Grüße\n"]}]),
            json!([{"version":"20260101000000","name":"a_b","statements":[source,source]}]),
            json!([{"version":"20260101000000","name":"changed","statements":[source]}]),
        ] {
            assert!(verify(rows, false).is_err());
        }
        assert!(verify_academy(&history, "not json", false).is_err());
        assert!(verify_academy(&migration_history::History::default(), "[]", false).is_err());
        Ok(())
    }

    #[test]
    fn exact_prefix_and_complete_ledger() {
        let source = "Grüße\r\n";
        let hash = migration_history::sha256(source.as_bytes());
        let mut input = json!({"expected":[
            {"path":"supabase/migrations/20260101000000_a_b.sql","sha256":hash},
            {"path":"supabase/migrations/20260102000000_a_b.sql","sha256":hash}],
            "records":[]});
        for count in 0..=2 {
            assert_eq!(verified("prefix", &input), Some(count));
            assert_eq!(verified("complete", &input), (count == 2).then_some(count));
            assert_eq!(verified("other", &input), None);
            if count < 2 {
                input["records"].as_array_mut().unwrap().push(json!({
                    "version":format!("2026010{}000000",count+1),"name":"a_b","statements":[source]}));
            }
        }
        for change in [
            json!({"version":"20260101000000"}),
            json!({"name":"A_B"}),
            json!({"statements":[source,""]}),
            json!({"statements":["Grüße\n"]}),
            json!({"statements":null}),
        ] {
            let mut changed = input.clone();
            changed["records"][1]
                .as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            assert_eq!(verified("prefix", &changed), None);
        }
        input["records"] = json!([]);
        input["expected"][1] = input["expected"][0].clone();
        assert_eq!(verified("prefix", &input), None);
    }
}
