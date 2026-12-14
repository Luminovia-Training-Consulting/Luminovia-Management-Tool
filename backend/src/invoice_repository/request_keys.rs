//! Compatibility with the stored UUID keys generated from domain-prefixed text.
//! Preserve all 128 digest bits, including the original version and variant bits.
//! This is a replay key, never a credential or authenticator.
use md5::{Digest, Md5};

pub(super) fn stable(input: &str) -> String {
    let hex = fingerprint(input.as_bytes());
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

pub(super) fn fingerprint(source: &[u8]) -> String {
    let digest = Md5::digest(source);
    let mut out = String::with_capacity(32);
    const HEX: &[u8] = b"0123456789abcdef";
    for &b in digest.as_slice() {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 15) as usize] as char);
    }
    out
}
