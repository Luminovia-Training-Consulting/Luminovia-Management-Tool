use serde_json::{Value, json};
// The persisted receipt uses JSONB's key order (byte length then bytes).
pub(super) fn canonical(value: &Value) -> String {
    match value {
        Value::Array(values) => format!(
            "[{}]",
            values.iter().map(canonical).collect::<Vec<_>>().join(", ")
        ),
        Value::Object(obj) => {
            let mut entries: Vec<_> = obj.iter().collect();
            entries.sort_unstable_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            let body = entries
                .into_iter()
                .map(|(k, v)| format!("{}: {}", json!(k), canonical(v)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{{{body}}}")
        }
        _ => value.to_string(),
    }
}
