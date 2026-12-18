//! Strongly typed identifiers for PostgreSQL UUID values.
//!
//! These types preserve the UUID’s 16 bytes and distinguish user IDs from
//! organisation IDs at compile time. They describe representation only: a
//! parsed ID does not imply that a record exists or that its holder has any
//! role or authority. Callers remain responsible for authorization and
//! existence checks.

use core::fmt;
use core::str::FromStr;

/// A UUID identifying a user.
///
/// Construct values by parsing the canonical UUID text form or from trusted
/// UUID bytes. Possession of this value does not establish user existence or
/// authorize an operation.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct UserId([u8; 16]);

/// A UUID identifying an organisation.
///
/// Construct values by parsing the canonical UUID text form or from trusted
/// UUID bytes. Possession of this value does not establish organisation
/// existence or authorize an operation.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct OrganisationId([u8; 16]);

/// An error returned when text is not a UUID in the required 8-4-4-4-12 form.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseUuidError {
    /// The input is not exactly 36 bytes long.
    InvalidLength,
    /// An expected separator byte is not an ASCII hyphen.
    InvalidSeparator,
    /// A UUID digit is not an ASCII hexadecimal character.
    InvalidHexDigit,
}

impl fmt::Display for ParseUuidError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength => formatter.write_str("UUID must be exactly 36 bytes"),
            Self::InvalidSeparator => formatter.write_str("UUID must use the 8-4-4-4-12 form"),
            Self::InvalidHexDigit => formatter.write_str("UUID digits must be ASCII hexadecimal"),
        }
    }
}

impl std::error::Error for ParseUuidError {}

/// Whether a storage key component uses the canonical lowercase UUID spelling.
pub fn canonical_uuid(input: &str) -> bool {
    is_uuid_lower(input)
}

/// Whether text uses the lowercase 8-4-4-4-12 hexadecimal UUID spelling.
///
/// Accepts any valid hexadecimal digits without checking RFC version or variant
/// bits, and rejects uppercase ASCII hex digits.
pub fn is_uuid_lower(input: &str) -> bool {
    parse_uuid_bytes(input).is_ok() && !input.bytes().any(|b| b.is_ascii_uppercase())
}

/// Whether text uses the 8-4-4-4-12 hexadecimal UUID spelling in either case.
///
/// Accepts lowercase, uppercase, and mixed-case ASCII hexadecimal digits
/// without checking RFC version or variant bits.
pub fn is_uuid_any_case(input: &str) -> bool {
    parse_uuid_bytes(input).is_ok()
}

/// Validates 8-4-4-4-12 hexadecimal UUID text and returns its lowercase spelling.
pub fn uuid_lower(input: &str) -> Result<String, ParseUuidError> {
    parse_uuid_bytes(input)?;
    Ok(input.to_ascii_lowercase())
}

/// Generate a random RFC 4122 version 4 UUID string in canonical lowercase form.
#[cfg(feature = "finance-db")]
pub fn random_uuid_v4() -> Result<String, getrandom::Error> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(UserId::from_bytes(bytes).to_string())
}

/// Parses exactly 36 bytes of UUID text into its 16-byte representation.
///
/// The parser accepts uppercase and lowercase ASCII hexadecimal digits,
/// requires hyphens at byte offsets 8, 13, 18, and 23, and rejects all other
/// input. Its fixed-length scan bounds work independently of caller input
/// size.
pub(crate) fn parse_uuid_bytes(input: &str) -> Result<[u8; 16], ParseUuidError> {
    let source = input.as_bytes();
    if source.len() != 36 {
        return Err(ParseUuidError::InvalidLength);
    }

    let mut result = [0_u8; 16];
    let mut output_index = 0;
    let mut high_nibble = None;

    for (index, &byte) in source.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if byte != b'-' {
                return Err(ParseUuidError::InvalidSeparator);
            }
            continue;
        }

        let nibble = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return Err(ParseUuidError::InvalidHexDigit),
        };

        if let Some(high) = high_nibble.take() {
            result[output_index] = (high << 4) | nibble;
            output_index += 1;
        } else {
            high_nibble = Some(nibble);
        }
    }

    // The fixed layout above guarantees 16 complete bytes. Keep the check so
    // future changes to the layout cannot accidentally return partial data.
    if output_index != result.len() || high_nibble.is_some() {
        return Err(ParseUuidError::InvalidLength);
    }

    Ok(result)
}

/// Formats 16 UUID bytes using lowercase canonical 8-4-4-4-12 text.
fn format_uuid(bytes: &[u8; 16], formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            formatter.write_str("-")?;
        }
        write!(formatter, "{byte:02x}")?;
    }
    Ok(())
}

impl UserId {
    /// Creates a user ID from its PostgreSQL UUID bytes.
    ///
    /// Callers must ensure these bytes came from the intended UUID column;
    /// this constructor does not check database existence or authority.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// Returns the underlying PostgreSQL UUID bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl OrganisationId {
    /// Creates an organisation ID from its PostgreSQL UUID bytes.
    ///
    /// Callers must ensure these bytes came from the intended UUID column;
    /// this constructor does not check database existence or authority.
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// Returns the underlying PostgreSQL UUID bytes.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl FromStr for UserId {
    type Err = ParseUuidError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_uuid_bytes(input).map(Self)
    }
}

impl FromStr for OrganisationId {
    type Err = ParseUuidError;

    fn from_str(input: &str) -> Result<Self, Self::Err> {
        parse_uuid_bytes(input).map(Self)
    }
}

impl fmt::Display for UserId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_uuid(&self.0, formatter)
    }
}

impl fmt::Display for OrganisationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        format_uuid(&self.0, formatter)
    }
}

#[cfg(test)]
mod tests {
    //! These tests protect strict text parsing and canonical formatting.
    //! They use only in-memory values and create no external state.

    use super::{
        OrganisationId, ParseUuidError, UserId, canonical_uuid, is_uuid_any_case, is_uuid_lower,
        uuid_lower,
    };
    use core::str::FromStr;

    #[test]
    fn parses_mixed_case_and_formats_canonical_lowercase() {
        let id = UserId::from_str("A0B1C2D3-e4f5-4678-9abc-DEF012345678")
            .expect("valid mixed-case UUID should parse");

        assert_eq!(id.to_string(), "a0b1c2d3-e4f5-4678-9abc-def012345678");
        assert_eq!(
            id.as_bytes(),
            &[
                0xa0, 0xb1, 0xc2, 0xd3, 0xe4, 0xf5, 0x46, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x12, 0x34,
                0x56, 0x78,
            ]
        );
    }

    #[test]
    fn parses_nil_and_all_bits_set() {
        let nil = OrganisationId::from_str("00000000-0000-0000-0000-000000000000")
            .expect("nil UUID should parse");
        let maximum = OrganisationId::from_str("FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF")
            .expect("all-bits-set UUID should parse");

        assert_eq!(nil.as_bytes(), &[0; 16]);
        assert_eq!(maximum.as_bytes(), &[0xff; 16]);
        assert_eq!(maximum.to_string(), "ffffffff-ffff-ffff-ffff-ffffffffffff");
    }

    #[test]
    fn rejects_wrong_length_separator_and_non_hex_input() {
        assert_eq!(
            UserId::from_str("00000000-0000-0000-0000-00000000000"),
            Err(ParseUuidError::InvalidLength)
        );
        assert_eq!(
            UserId::from_str("000000000-000-0000-0000-000000000000"),
            Err(ParseUuidError::InvalidSeparator)
        );
        assert_eq!(
            UserId::from_str("00000000-0000-0000-0000-00000000000g"),
            Err(ParseUuidError::InvalidHexDigit)
        );
    }

    #[test]
    fn rejects_noncanonical_spellings() {
        for input in [
            "",
            "00000000000000000000000000000000",
            "{00000000-0000-0000-0000-000000000000}",
            "urn:uuid:00000000-0000-0000-0000-000000000000",
            "00000000-0000-0000-0000-000000000000 ",
        ] {
            assert_eq!(UserId::from_str(input), Err(ParseUuidError::InvalidLength));
        }

        assert_eq!(
            UserId::from_str("0000000--0000-0000-0000-000000000000"),
            Err(ParseUuidError::InvalidHexDigit)
        );
    }

    #[test]
    fn requires_each_of_the_four_hyphens() {
        for offset in [8, 13, 18, 23] {
            let mut input = *b"00000000-0000-0000-0000-000000000000";
            input[offset] = b'0';
            let input = core::str::from_utf8(&input).expect("ASCII fixture");

            assert_eq!(
                UserId::from_str(input),
                Err(ParseUuidError::InvalidSeparator)
            );
        }
    }

    #[test]
    fn rejects_unicode_digits_and_non_ascii_separators() {
        assert_eq!(
            UserId::from_str("٠000000-0000-0000-0000-000000000000"),
            Err(ParseUuidError::InvalidHexDigit)
        );
        assert_eq!(
            UserId::from_str("00000000‐0000-0000-0000-000000000000"),
            Err(ParseUuidError::InvalidLength)
        );
    }

    #[test]
    fn parse_display_parse_roundtrips_both_types() {
        let user = UserId::from_str("12345678-9abc-def0-1234-56789abcdef0")
            .expect("valid user UUID should parse");
        let organisation = OrganisationId::from_str("fedcba98-7654-3210-fedc-ba9876543210")
            .expect("valid organisation UUID should parse");

        assert_eq!(UserId::from_str(&user.to_string()), Ok(user));
        assert_eq!(
            OrganisationId::from_str(&organisation.to_string()),
            Ok(organisation)
        );
        assert_eq!(UserId::from_bytes(*user.as_bytes()), user);
        assert_eq!(
            OrganisationId::from_bytes(*organisation.as_bytes()),
            organisation
        );
    }

    #[test]
    fn validates_lowercase_and_any_case_uuids_without_version_check() {
        let lower_non_rfc = "00000000-0000-0000-0000-000000000000";
        let lower_max = "ffffffff-ffff-ffff-ffff-ffffffffffff";
        let mixed = "A0B1C2D3-e4f5-0678-0abc-DEF012345678";
        let upper = "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF";

        for valid_lower in [
            lower_non_rfc,
            lower_max,
            "12345678-9abc-def0-1234-56789abcdef0",
        ] {
            assert!(canonical_uuid(valid_lower));
            assert!(is_uuid_lower(valid_lower));
            assert!(is_uuid_any_case(valid_lower));
        }

        for upper_or_mixed in [mixed, upper] {
            assert!(!canonical_uuid(upper_or_mixed));
            assert!(!is_uuid_lower(upper_or_mixed));
            assert!(is_uuid_any_case(upper_or_mixed));
        }

        for invalid in [
            "",
            "00000000000000000000000000000000",
            "00000000-0000-0000-0000-00000000000",
            "000000000-0000-0000-0000-00000000000",
            "00000000-0000-0000-0000-00000000000g",
            "00000000-0000-0000-0000-00000000000G",
        ] {
            assert!(!is_uuid_lower(invalid));
            assert!(!is_uuid_any_case(invalid));
        }
    }

    #[test]
    fn uuid_lower_validates_and_lowercases() {
        assert_eq!(
            uuid_lower("A0B1C2D3-e4f5-4678-9abc-DEF012345678"),
            Ok("a0b1c2d3-e4f5-4678-9abc-def012345678".to_owned())
        );
        assert_eq!(
            uuid_lower("12345678-9abc-def0-1234-56789abcdef0"),
            Ok("12345678-9abc-def0-1234-56789abcdef0".to_owned())
        );
        assert_eq!(
            uuid_lower("00000000-0000-0000-0000-00000000000"),
            Err(ParseUuidError::InvalidLength)
        );
        assert_eq!(
            uuid_lower("000000000-0000-0000-0000-00000000000"),
            Err(ParseUuidError::InvalidSeparator)
        );
        assert_eq!(
            uuid_lower("00000000-0000-0000-0000-00000000000g"),
            Err(ParseUuidError::InvalidHexDigit)
        );
    }

    #[cfg(feature = "finance-db")]
    #[test]
    fn random_uuid_v4_has_canonical_lowercase_rfc4122_layout() {
        let first = super::random_uuid_v4().unwrap();
        let second = super::random_uuid_v4().unwrap();
        assert!(is_uuid_lower(&first));
        assert!(is_uuid_lower(&second));
        assert_ne!(first, second);
        let bytes = super::parse_uuid_bytes(&first).unwrap();
        assert_eq!(bytes[6] >> 4, 4);
        assert_eq!(bytes[8] >> 6, 2);
    }
}
