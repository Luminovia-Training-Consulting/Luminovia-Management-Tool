//! Bind a removal receipt to a single GoTrue account incarnation. Only the
//! canonical UUID and creation instant enter the digest. Email is mutable.
use sha2::{Digest, Sha256};

pub fn fingerprint(target: &str, microseconds: i64) -> String {
    let hash = Sha256::digest(format!("{target}:{microseconds}").as_bytes());
    crate::hex::encode_lower(&hash)
}
