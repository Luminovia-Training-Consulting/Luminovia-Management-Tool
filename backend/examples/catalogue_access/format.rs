//! Match the historical jsonb_pretty evidence bytes, including empty arrays.
//! Catalogue report nesting is fixed. No user-provided JSON is accepted.
use serde_json::Value;
use std::io::{self, Write};

pub(super) fn write(out: &mut impl Write, value: &Value, depth: usize) -> io::Result<()> {
    let pad = "    ".repeat(depth);
    let next = depth + 1;
    match value {
        Value::Array(items) => {
            writeln!(out, "[")?;
            for (i, item) in items.iter().enumerate() {
                write!(out, "{pad}    ")?;
                write(out, item, next)?;
                writeln!(out, "{}", if i + 1 == items.len() { "" } else { "," })?;
            }
            write!(out, "{pad}]")
        }
        Value::Object(map) => {
            let mut fields: Vec<_> = map.iter().collect();
            fields.sort_unstable_by_key(|(name, _)| (name.len(), *name));
            writeln!(out, "{{")?;
            for (i, (key, item)) in fields.into_iter().enumerate() {
                write!(out, "{pad}    ")?;
                serde_json::to_writer(&mut *out, key)?;
                write!(out, ": ")?;
                write(out, item, next)?;
                writeln!(out, "{}", if i + 1 == map.len() { "" } else { "," })?;
            }
            write!(out, "{pad}}}")
        }
        _ => Ok(serde_json::to_writer(out, value)?),
    }
}
#[test]
fn empty_inventory_keeps_the_replay_digest_format() {
    let mut out = Vec::new();
    write(
        &mut out,
        &serde_json::json!({"bigger":[],"z":null,"a":true}),
        0,
    )
    .unwrap();
    assert_eq!(
        out,
        b"{\n    \"a\": true,\n    \"z\": null,\n    \"bigger\": [\n    ]\n}"
    );
}
