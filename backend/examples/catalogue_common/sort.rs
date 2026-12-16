use serde_json::Value;
// PostgreSQL jsonb sorts object keys by UTF-8 byte length, then bytes.
// Serialize each
// edge once so the byte comparison also accounts for escaped identifiers.
pub(super) fn append_jsonb_text(out: &mut Vec<u8>, value: &Value) {
    if let Value::Array(items) = value {
        out.push(b'[');
        for (index, item) in items.iter().enumerate() {
            if index > 0 {
                out.extend_from_slice(b", ");
            }
            append_jsonb_text(out, item);
        }
        out.push(b']');
        return;
    }
    let Value::Object(object) = value else {
        serde_json::to_writer(out, value).expect("JSON value writes to memory");
        return;
    };
    let mut fields: Vec<_> = object.iter().collect();
    fields.sort_unstable_by_key(|(name, _)| (name.len(), name.as_bytes()));
    out.push(b'{');
    for (index, (name, field)) in fields.into_iter().enumerate() {
        if index != 0 {
            out.extend_from_slice(b", ");
        }
        serde_json::to_writer(&mut *out, name).expect("JSON key writes to memory");
        out.extend_from_slice(b": ");
        append_jsonb_text(out, field);
    }
    out.push(b'}');
}
