use super::ledger::Ledger;
use serde_json::Value;
pub(super) fn read<'a>(
    lines: &mut impl Iterator<Item = &'a str>,
    operational: bool,
) -> Option<Value> {
    match lines.next()? {
        "absent" => return Some(Value::Null),
        "ledger" => {}
        _ => return None,
    }
    let mut ledger = Ledger::default();
    for line in lines {
        if line == "ledger-end" {
            return Some(ledger.receipt(operational));
        }
        let entry: Value = serde_json::from_str(line).ok()?;
        let fields = entry.as_array()?;
        if fields.len() != 1 + usize::from(operational) {
            return None;
        }
        let hash = match fields.get(1) {
            None | Some(Value::Null) => None,
            Some(value) => Some(value.as_str()?),
        };
        ledger.push(fields[0].as_str()?, hash)?;
    }
    None
}
