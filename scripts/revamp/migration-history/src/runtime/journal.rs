//! Validate journal entries before replay, and prove full coverage afterwards.
//! Input is in database version order. Never sort away a gap or duplicate.
use serde_json::Value;
use std::io::{self, Read};

const MAX_INPUT: u64 = 80 << 20;
fn invalid() -> io::Error {
    io::Error::other("Invalid migration journal")
}

fn verified(mode: &str, data: &Value) -> Option<usize> {
    let expected = data.get("expected")?.as_array()?;
    let records = data.get("records")?.as_array()?;
    if !(1..=4096).contains(&expected.len())
        || !super::inventory::valid_rows(expected, false)
        || !match mode {
            "prefix" => records.len() <= expected.len(),
            "complete" => records.len() == expected.len(),
            _ => false,
        }
    {
        return None;
    }
    for (record, row) in records.iter().zip(expected) {
        let path = row["path"].as_str()?.strip_prefix("supabase/migrations/")?;
        let (version, name) = path.strip_suffix(".sql")?.split_once('_')?;
        let [Value::String(source)] = record["statements"].as_array()?.as_slice() else {
            return None;
        };
        if record.as_object()?.len() != 3
            || record["version"] != version
            || record["name"] != name
            || row["sha256"] != migration_history::sha256(source.as_bytes())
        {
            return None;
        }
    }
    Some(records.len())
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
