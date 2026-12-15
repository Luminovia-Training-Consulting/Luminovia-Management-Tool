//! Compatibility with the stored UUID keys generated from domain-prefixed text.
//! Preserve all 128 digest bits, including the original version and variant bits.
//! This is a replay key, never a credential or authenticator.
use md5::{Digest, Md5};

pub(super) fn stable(input: &str) -> String {
    format_id(&fingerprint(input.as_bytes()))
}

/// Fresh identifiers for commands that need a key before writing a row.
/// Entropy failures abort the command. Do not substitute a predictable key.
pub(super) fn fresh() -> Result<String, super::ReadError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| super::ReadError::Unavailable)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(format_id(&format!("{:032x}", u128::from_be_bytes(bytes))))
}
fn format_id(hex: &str) -> String {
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
    hex(Md5::digest(source).as_slice())
}

/// API, integration and launch secrets use a full 256 bits of OS entropy.
/// Never derive these from the deterministic replay keys above.
pub(super) fn secret() -> Result<String, super::ReadError> {
    let mut bytes = zeroize::Zeroizing::new([0u8; 32]);
    getrandom::fill(bytes.as_mut()).map_err(|_| super::ReadError::Unavailable)?;
    Ok(hex(bytes.as_ref()))
}

pub(super) fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    const HEX: &[u8] = b"0123456789abcdef";
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 15) as usize] as char);
    }
    out
}
