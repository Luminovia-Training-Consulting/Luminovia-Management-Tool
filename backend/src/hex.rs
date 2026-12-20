//! Shared lowercase hexadecimal encoding, validation, and SHA-256 digest helpers.

/// Encode `bytes` as a lowercase hexadecimal string.
pub fn encode_lower(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Decode an even-length lowercase ASCII hexadecimal string into bytes.
/// Returns `None` on odd length or any character outside `0-9` and `a-f`.
pub fn decode_lower(text: &str) -> Option<Vec<u8>> {
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        }
    }
    if !text.len().is_multiple_of(2) {
        return None;
    }
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Some((nibble(pair[0])? << 4) | nibble(pair[1])?))
        .collect()
}

/// Return `true` when `value` has exact byte length `expected_len` and
/// contains only lowercase ASCII hexadecimal characters (`0-9`, `a-f`).
pub fn is_lower_hex(value: &str, expected_len: usize) -> bool {
    is_lower_hex_bytes(value.as_bytes(), expected_len)
}

/// Return `true` when `bytes` has exact length `expected_len` and
/// contains only lowercase ASCII hexadecimal bytes (`b'0'..=b'9'`, `b'a'..=b'f'`).
pub fn is_lower_hex_bytes(bytes: &[u8], expected_len: usize) -> bool {
    bytes.len() == expected_len
        && bytes
            .iter()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}

/// Return `true` when `bytes` has exact length 64 and contains only ASCII
/// hexadecimal bytes (`0-9`, `a-f`, `A-F`).
pub fn is_hex_key64(bytes: &[u8]) -> bool {
    bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit)
}

/// Compute the lowercase hexadecimal SHA-256 digest of `bytes`.
#[cfg(any(
    feature = "finance-db",
    feature = "contract-review",
    feature = "revamp-tools",
    feature = "ci-tools",
    feature = "h5p-runtime"
))]
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    format!("{:x}", Sha256::digest(bytes))
}

/// Generate `num_bytes` cryptographically random bytes encoded as lowercase hexadecimal.
#[cfg(any(feature = "finance-db", feature = "ci-tools"))]
pub fn random_hex(num_bytes: usize) -> Result<String, getrandom::Error> {
    let mut bytes = vec![0u8; num_bytes];
    getrandom::fill(&mut bytes)?;
    Ok(encode_lower(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_lower_round_trips_all_byte_values() {
        assert_eq!(encode_lower(b""), "");
        assert_eq!(encode_lower(&[0x00, 0x0f, 0x10, 0xab, 0xff]), "000f10abff");

        let all_bytes: Vec<u8> = (0..=u8::MAX).collect();
        let encoded = encode_lower(&all_bytes);
        assert_eq!(encoded.len(), 512);
        assert!(is_lower_hex(&encoded, 512));
        assert_eq!(decode_lower(&encoded).unwrap(), all_bytes);
    }

    #[test]
    fn decode_lower_rejects_odd_length_uppercase_and_invalid_bytes() {
        assert_eq!(decode_lower(""), Some(Vec::new()));
        assert_eq!(
            decode_lower("000f10abff"),
            Some(vec![0x00, 0x0f, 0x10, 0xab, 0xff])
        );
        assert_eq!(decode_lower("a"), None);
        assert_eq!(decode_lower("abC0"), None);
        assert_eq!(decode_lower("zz"), None);
        assert_eq!(decode_lower("0g"), None);
    }

    #[test]
    fn is_lower_hex_enforces_exact_length_and_lowercase_digits() {
        assert!(is_lower_hex("", 0));
        assert!(is_lower_hex("0123456789abcdef", 16));
        assert!(is_lower_hex_bytes(b"0123456789abcdef", 16));

        assert!(!is_lower_hex("0123456789abcdef", 15));
        assert!(!is_lower_hex("0123456789abcdef", 17));
        assert!(!is_lower_hex("0123456789abcdeF", 16));
        assert!(!is_lower_hex("0123456789ABCDEF", 16));
        assert!(!is_lower_hex("0123456789abcdeg", 16));
        assert!(!is_lower_hex("0123456789abcde-", 16));
        assert!(!is_lower_hex("ä", 2));
        assert!(!is_lower_hex_bytes(b"0123456789abcdeF", 16));
    }

    #[test]
    fn is_hex_key64_accepts_64_ascii_hex_bytes_any_case() {
        assert!(is_hex_key64(&[b'a'; 64]));
        assert!(is_hex_key64(&[b'F'; 64]));
        assert!(is_hex_key64(
            b"0123456789abcdefABCDEF0123456789abcdefABCDEF0123456789abcdefABCD"
        ));

        assert!(!is_hex_key64(&[b'a'; 63]));
        assert!(!is_hex_key64(&[b'a'; 65]));
        assert!(!is_hex_key64(&[b'g'; 64]));
        assert!(!is_hex_key64(&[b'G'; 64]));
        assert!(!is_hex_key64(b""));
    }

    #[cfg(any(
        feature = "finance-db",
        feature = "contract-review",
        feature = "revamp-tools",
        feature = "ci-tools",
        feature = "h5p-runtime"
    ))]
    #[test]
    fn sha256_hex_matches_known_vectors() {
        let empty = sha256_hex(b"");
        assert_eq!(
            empty,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert!(is_lower_hex(&empty, 64));

        let abc = sha256_hex(b"abc");
        assert_eq!(
            abc,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_lower_hex(&abc, 64));
    }

    #[cfg(any(feature = "finance-db", feature = "ci-tools"))]
    #[test]
    fn random_hex_generates_lowercase_hex_of_expected_byte_length() {
        assert_eq!(random_hex(0).unwrap(), "");
        for num_bytes in [6, 16, 32] {
            let value = random_hex(num_bytes).unwrap();
            assert!(is_lower_hex(&value, num_bytes * 2));
        }
        assert_ne!(random_hex(16).unwrap(), random_hex(16).unwrap());
    }
}
