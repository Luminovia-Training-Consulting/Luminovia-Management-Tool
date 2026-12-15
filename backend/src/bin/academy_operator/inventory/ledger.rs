use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// One ordered fingerprint for both sqlx and read-only line snapshots.
#[derive(Default)]
pub(in super::super) struct Ledger {
    count: usize,
    last: Option<String>,
    hash: Sha256,
    incomplete: bool,
}
impl Ledger {
    pub(in super::super) fn push(&mut self, version: &str, hash: Option<&str>) -> Option<()> {
        if version.len() != 14
            || !version.bytes().all(|c| c.is_ascii_digit())
            || self.last.as_deref().is_some_and(|last| last >= version)
        {
            return None;
        }
        if let Some(hash) = hash {
            if !luminovia_backend::upload_policy::canonical_sha256(hash) {
                return None;
            }
            if self.count != 0 {
                self.hash.update(b"\n");
            }
            self.hash.update(version.as_bytes());
            self.hash.update(b":");
            self.hash.update(hash.as_bytes());
        } else {
            self.incomplete = true;
        }
        self.count = self.count.checked_add(1)?;
        self.last = Some(version.to_owned());
        Some(())
    }
    pub(in super::super) fn empty(&self) -> bool {
        self.count == 0
    }
    pub(in super::super) fn receipt(self, operational: bool) -> Value {
        let mut result = json!({"count":self.count,"last_version":self.last});
        if operational {
            result["sha256"] =
                json!((!self.incomplete).then(|| format!("{:x}", self.hash.finalize())));
        }
        result
    }
}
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
