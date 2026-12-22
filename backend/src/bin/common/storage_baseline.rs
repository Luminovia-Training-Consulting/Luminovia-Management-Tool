//! Hash the canonical ordered manifest one row at a time. Both fields have
//! restricted ASCII alphabets, so neither requires escaping in JSON.
#[path = "storage_pin.rs"]
mod pin;
use pin::{PREFIX_COUNT, PREFIX_HASH, PREFIX_THROUGH};
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(crate) struct Baseline {
    count: u64,
    last: String,
    digest: Sha256,
}

impl Baseline {
    pub(crate) fn push(&mut self, version: &str, sha256: &str) -> Result<(), &'static str> {
        if version.len() != 14
            || !version.bytes().all(|b| b.is_ascii_digit())
            || sha256.len() != 64
            || !sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            || self.last.as_str() >= version
            || self.count >= PREFIX_COUNT
        {
            return Err("unexpected installed storage baseline");
        }
        self.digest
            .update(if self.count == 0 { b"[" } else { b"," });
        self.digest.update(br#"{"sha256":""#);
        self.digest.update(sha256);
        self.digest.update(br#"","version":""#);
        self.digest.update(version);
        self.digest.update(br#""}"#);
        self.count += 1;
        version.clone_into(&mut self.last);
        Ok(())
    }
    pub(crate) fn matches(&self) -> bool {
        self.count == PREFIX_COUNT
            && self.last == PREFIX_THROUGH
            && luminovia_backend::hex::encode_lower(
                &self.digest.clone().chain_update(b"]").finalize(),
            ) == PREFIX_HASH
    }
}
