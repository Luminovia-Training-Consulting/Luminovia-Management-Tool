use serde_json::Value;
mod course;
mod numeric;
pub(super) use course::CourseDigest;

// Keep the original number spelling for previously issued Rust receipts.
pub(super) fn canonical(value: &Value) -> String {
    let mut out = String::new();
    if encode(value, &mut out, None).is_none() {
        panic!("receipt encoding has no size or numeric limit");
    }
    out
}

// Match JSONB text for externally persisted hashes and payload limits.
pub(super) fn jsonb(value: &Value, max_bytes: usize) -> Option<String> {
    let mut out = String::new();
    encode(value, &mut out, Some(max_bytes))?;
    Some(out)
}

fn encode(value: &Value, out: &mut String, jsonb_limit: Option<usize>) -> Option<()> {
    match value {
        Value::Array(values) => {
            out.push('[');
            for (index, v) in values.iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                encode(v, out, jsonb_limit)?;
            }
            out.push(']');
        }
        Value::Object(obj) => {
            let mut entries: Vec<_> = obj.iter().collect();
            // JSONB orders keys by byte length, then by UTF-8 bytes.
            entries.sort_unstable_by(|(a, _), (b, _)| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            out.push('{');
            for (index, (key, v)) in entries.into_iter().enumerate() {
                if index != 0 {
                    out.push_str(", ");
                }
                if jsonb_limit.is_some() && key.contains('\0') {
                    return None;
                }
                out.push_str(&serde_json::to_string(key).ok()?);
                out.push_str(": ");
                encode(v, out, jsonb_limit)?;
            }
            out.push('}');
        }
        Value::Number(n) if jsonb_limit.is_some() => numeric::append(out, &n.to_string())?,
        Value::String(s) if jsonb_limit.is_some() && s.contains('\0') => return None,
        _ => out.push_str(&value.to_string()),
    }
    if jsonb_limit.is_some_and(|limit| out.len() > limit) {
        return None;
    }
    Some(())
}
