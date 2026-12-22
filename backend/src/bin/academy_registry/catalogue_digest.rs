//! Keep the reviewed JavaScript fingerprints stable. Integer-index keys
//! precede UTF-16-sorted properties. Arrays retain their original order.
//! Feed SHA-256 directly to avoid another copy of the complete document.
use serde_json::Value;
use sha2::{Digest, Sha256};

fn index_key(key: &str) -> Option<u32> {
    if key == "0" {
        return Some(0);
    }
    if key.is_empty() || key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value = key.parse::<u64>().ok()?;
    (value < u32::MAX as u64).then_some(value as u32)
}

fn key_order(a: &str, b: &str) -> std::cmp::Ordering {
    match (index_key(a), index_key(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.encode_utf16().cmp(b.encode_utf16()),
    }
}

struct HashWriter<'a>(&'a mut Sha256);

impl std::io::Write for HashWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn write_value(value: &Value, out: &mut Sha256) -> Result<(), ()> {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            serde_json::to_writer(HashWriter(out), value).map_err(|_| ())
        }
        Value::Array(values) => {
            out.update(b"[");
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.update(b",");
                }
                write_value(item, out)?;
            }
            out.update(b"]");
            Ok(())
        }
        Value::Object(object) => {
            let mut keys: Vec<_> = object.keys().collect();
            keys.sort_by(|a, b| key_order(a, b));
            out.update(b"{");
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.update(b",");
                }
                serde_json::to_writer(HashWriter(&mut *out), key).map_err(|_| ())?;
                out.update(b":");
                write_value(&object[key], out)?;
            }
            out.update(b"}");
            Ok(())
        }
    }
}

pub(super) fn digest(document: &Value) -> Option<String> {
    let mut canonical = Sha256::new();
    write_value(document, &mut canonical).ok()?;
    Some(luminovia_backend::hex::encode_lower(&canonical.finalize()))
}
