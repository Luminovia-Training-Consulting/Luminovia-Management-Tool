use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// One ordered fingerprint for both sqlx and read-only line snapshots.
#[derive(Default)]
pub(super) struct Ledger {
    count: usize,
    last: Option<String>,
    hash: Sha256,
    incomplete: bool,
}
impl Ledger {
    pub(super) fn push(&mut self, version: &str, hash: Option<&str>) -> Option<()> {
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
            if !self.empty() {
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
    pub(super) fn empty(&self) -> bool {
        self.count == 0
    }
    pub(super) fn receipt(self, operational: bool) -> Value {
        let mut result = json!({"count":self.count,"last_version":self.last});
        if operational {
            result["sha256"] = json!(
                (!self.incomplete)
                    .then(|| luminovia_backend::hex::encode_lower(&self.hash.finalize()))
            );
        }
        result
    }
}
