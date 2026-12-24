//! Strict `Authorization: Bearer <token>` header parsing.

/// Returns `true` when `token` is non-empty and contains no ASCII whitespace
/// or ASCII control characters.
pub fn is_valid_token(token: &str) -> bool {
    !token.is_empty()
        && !token
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
}

/// Extracts the token from an `Authorization` header value with an exact
/// `"Bearer "` prefix, a single space separator, and a non-empty token
/// containing no ASCII whitespace or ASCII control characters.
pub fn bearer_token(header_value: &str) -> Option<&str> {
    header_value
        .strip_prefix("Bearer ")
        .filter(|token| is_valid_token(token))
}

/// Extracts the token with [`bearer_token`] and requires every byte of the
/// token to satisfy `valid_byte`.
pub fn bearer_token_with(
    header_value: &str,
    mut valid_byte: impl FnMut(u8) -> bool,
) -> Option<&str> {
    bearer_token(header_value).filter(|token| token.bytes().all(&mut valid_byte))
}

#[cfg(test)]
mod tests {
    use super::{bearer_token, bearer_token_with, is_valid_token};

    #[test]
    fn accepts_strict_bearer_token() {
        assert_eq!(bearer_token("Bearer abc"), Some("abc"));
        assert_eq!(
            bearer_token("Bearer header.payload-1_2~+/="),
            Some("header.payload-1_2~+/=")
        );
    }

    #[test]
    fn requires_case_sensitive_bearer_scheme() {
        for header in ["bearer abc", "BEARER abc", "bEaReR abc", "Basic abc", "abc"] {
            assert_eq!(bearer_token(header), None, "{header:?}");
        }
    }

    #[test]
    fn requires_single_space_and_non_empty_token() {
        for header in [
            "",
            "Bearer",
            "Bearer ",
            " Bearer abc",
            "Bearer  abc",
            "Bearer\tabc",
            "Bearer abc ",
            "Bearer a b",
            "Bearer a\tb",
        ] {
            assert_eq!(bearer_token(header), None, "{header:?}");
        }
    }

    #[test]
    fn rejects_ascii_control_characters() {
        for header in [
            "Bearer abc\n",
            "Bearer abc\r",
            "Bearer abc\0def",
            "Bearer \x1fabc",
            "Bearer abc\x7f",
        ] {
            assert_eq!(bearer_token(header), None, "{header:?}");
        }
    }

    #[test]
    fn valid_token_matches_non_empty_non_whitespace_non_control() {
        assert!(is_valid_token("token-123"));
        assert!(!is_valid_token(""));
        assert!(!is_valid_token("bad token"));
        assert!(!is_valid_token("bad\ttoken"));
        assert!(!is_valid_token("bad\ntoken"));
        assert!(!is_valid_token("bad\x00token"));
    }

    #[test]
    fn bearer_token_with_enforces_charset_and_base_rules() {
        let is_jwt_char = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-');
        assert_eq!(
            bearer_token_with("Bearer abc.DEF-123_4", is_jwt_char),
            Some("abc.DEF-123_4")
        );
        assert_eq!(bearer_token_with("Bearer abc+def", is_jwt_char), None);
        assert_eq!(bearer_token_with("bearer abc.def", is_jwt_char), None);
        assert_eq!(bearer_token_with("Bearer  abc", |_| true), None);
        assert_eq!(bearer_token_with("Bearer ", |_| true), None);
    }
}
