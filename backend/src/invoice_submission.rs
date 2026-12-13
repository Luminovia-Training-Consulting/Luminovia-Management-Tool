//! Pure invoice submission parsing and due-date resolution.
//!
//! These helpers mirror the existing browser boundary: amounts accept trimmed
//! ASCII decimal input in original-currency cents, while dates are strict
//! `YYYY-MM-DD` Gregorian calendar dates. They perform no I/O or mutation.

/// Returns `true` for the ECMAScript whitespace code points removed by
/// `String.prototype.trim`, including Unicode separators and BOM.
fn is_ecmascript_whitespace(character: char) -> bool {
    matches!(
        character,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'..='\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// Parses the invoice form's non-negative decimal amount into integer cents.
///
/// Input is trimmed using ECMAScript whitespace semantics. The remaining
/// syntax is one to ten ASCII whole-number digits, optionally followed by
/// `.` or `,` and one or two ASCII fractional digits. No floating-point
/// conversion is used, so the maximum accepted amount remains exact.
pub fn parse_invoice_amount_cents(input: &str) -> Option<u64> {
    let trimmed = input.trim_matches(is_ecmascript_whitespace);
    if trimmed.is_empty() {
        return None;
    }

    let mut parts = trimmed.split(['.', ',']);
    let whole = parts.next()?;
    let fraction = parts.next();
    if parts.next().is_some()
        || whole.is_empty()
        || whole.len() > 10
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    let whole_value = whole.bytes().try_fold(0_u64, |value, byte| {
        value.checked_mul(10)?.checked_add(u64::from(byte - b'0'))
    })?;

    let fractional_cents = match fraction {
        None => 0,
        Some(digits)
            if !digits.is_empty()
                && digits.len() <= 2
                && digits.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            let value = digits.bytes().try_fold(0_u64, |value, byte| {
                value.checked_mul(10)?.checked_add(u64::from(byte - b'0'))
            })?;
            if digits.len() == 1 { value * 10 } else { value }
        }
        Some(_) => return None,
    };

    whole_value.checked_mul(100)?.checked_add(fractional_cents)
}

/// Parsed proleptic Gregorian date with a supported year range of 0001–9999.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct CalendarDate {
    year: u32,
    month: u32,
    day: u32,
}

impl CalendarDate {
    /// Parses only the fixed-width ASCII `YYYY-MM-DD` calendar-date format.
    fn parse(value: &str) -> Option<Self> {
        let bytes = value.as_bytes();
        if bytes.len() != 10
            || bytes[4] != b'-'
            || bytes[7] != b'-'
            || !bytes[..4].iter().all(u8::is_ascii_digit)
            || !bytes[5..7].iter().all(u8::is_ascii_digit)
            || !bytes[8..].iter().all(u8::is_ascii_digit)
        {
            return None;
        }

        let year = decimal_u32(&bytes[..4])?;
        let month = decimal_u32(&bytes[5..7])?;
        let day = decimal_u32(&bytes[8..])?;
        if year == 0 || !(1..=12).contains(&month) {
            return None;
        }

        let month_days = match month {
            2 if is_leap_year(year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        if day == 0 || day > month_days {
            return None;
        }

        Some(Self { year, month, day })
    }

    /// Advances one day, rejecting the unsupported year 10000 boundary.
    fn next_day(self) -> Option<Self> {
        let month_days = match self.month {
            2 if is_leap_year(self.year) => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };

        if self.day < month_days {
            return Some(Self {
                day: self.day + 1,
                ..self
            });
        }
        if self.month < 12 {
            return Some(Self {
                month: self.month + 1,
                day: 1,
                ..self
            });
        }
        if self.year < 9999 {
            return Some(Self {
                year: self.year + 1,
                month: 1,
                day: 1,
            });
        }
        None
    }

    /// Renders the canonical fixed-width RPC date representation.
    fn format(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Parses a short ASCII digit sequence without accepting signs or whitespace.
fn decimal_u32(bytes: &[u8]) -> Option<u32> {
    bytes.iter().try_fold(0_u32, |value, byte| {
        if !byte.is_ascii_digit() {
            return None;
        }
        value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))
    })
}

/// Applies the Gregorian leap-year rule, including century exceptions.
fn is_leap_year(year: u32) -> bool {
    year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
}

/// Adds calendar days to a strict `YYYY-MM-DD` Gregorian date.
///
/// Returns the canonical date for invoice and framework deadlines, or `None`
/// when the input is invalid or the result exceeds year 9999.
pub(crate) fn calendar_deadline(base: &str, days: u32) -> Option<String> {
    let mut date = CalendarDate::parse(base)?;
    for _ in 0..days {
        date = date.next_day()?;
    }
    Some(date.format())
}

/// Resolves the invoice due date, using issue date plus 30 days when blank.
///
/// A nonblank due date must be valid and on or after the issue date. Blankness
/// follows the source contract's empty-string check: only `""` requests the
/// fallback; whitespace is a nonblank invalid date.
pub fn resolve_invoice_due_date(issue: &str, due: &str) -> Option<String> {
    if due.is_empty() {
        return calendar_deadline(issue, 30);
    }

    let issued = CalendarDate::parse(issue)?;
    let resolved = CalendarDate::parse(due)?;
    (resolved >= issued).then(|| resolved.format())
}

#[cfg(test)]
mod tests {
    use super::{parse_invoice_amount_cents, resolve_invoice_due_date};

    #[test]
    fn mirrors_legacy_invoice_due_date_table() {
        let cases = [
            ("2024-01-30", "", Some("2024-02-29")),
            ("2025-01-30", "", Some("2025-03-01")),
            ("2026-03-15", "", Some("2026-04-14")),
            ("2026-12-20", "", Some("2027-01-19")),
            ("2025-02-29", "", None),
            ("2026-05-01", "2026-04-30", None),
            ("2026-05-01", "2026-05-32", None),
            ("2026-05-01T00:00:00Z", "", None),
            ("0000-05-01", "", None),
            ("9999-12-31", "", None),
            ("2026-05-01", "2026-05-01", Some("2026-05-01")),
            ("2026-05-01", "2026-07-01", Some("2026-07-01")),
            ("0001-01-01", "", Some("0001-01-31")),
            ("0100-02-29", "", None),
            ("0400-02-29", "", Some("0400-03-30")),
            ("9999-12-01", "", Some("9999-12-31")),
            ("9999-12-02", "", None),
            ("2026-05-01", " ", None),
            ("2026-05-01\n", "", None),
        ];
        for (issue, due, expected) in cases {
            assert_eq!(
                resolve_invoice_due_date(issue, due).as_deref(),
                expected,
                "issue={issue:?}, due={due:?}"
            );
        }
    }

    #[test]
    fn parses_legacy_amounts_and_preserves_exact_maximum() {
        assert_eq!(parse_invoice_amount_cents(" 12,34 "), Some(1234));
        assert_eq!(
            parse_invoice_amount_cents("9999999999.99"),
            Some(999_999_999_999)
        );
        assert_eq!(parse_invoice_amount_cents("0"), Some(0));
        for amount in ["", "5.001", "-20", "1,200.00", "10000000000"] {
            assert_eq!(parse_invoice_amount_cents(amount), None, "{amount:?}");
        }
    }

    #[test]
    fn trims_ecmascript_whitespace_and_requires_ascii_digits() {
        assert_eq!(
            parse_invoice_amount_cents("\u{FEFF}\u{00A0}0,01\u{202F}"),
            Some(1)
        );
        for amount in ["١", "１２", "1\u{200B}", "\u{0085}1", "\u{180E}1"] {
            assert_eq!(parse_invoice_amount_cents(amount), None, "{amount:?}");
        }
    }

    #[test]
    fn accepts_ecmascript_separator_whitespace() {
        for whitespace in ["\u{2007}", "\u{2028}", "\u{2029}", "\u{202F}", "\u{FEFF}"] {
            assert_eq!(
                parse_invoice_amount_cents(&format!("{whitespace}0,01{whitespace}")),
                Some(1),
                "whitespace={whitespace:?}"
            );
        }
    }

    #[test]
    fn rejects_non_ascii_bytes_at_date_field_boundaries() {
        // Each string is exactly ten UTF-8 bytes. The two-byte `é` crosses
        // byte offset 4 or 7, guarding against invalid-boundary slicing.
        for issue in ["123é-5-01", "2026-0é-1"] {
            assert_eq!(issue.len(), 10);
            assert_eq!(resolve_invoice_due_date(issue, ""), None, "{issue:?}");
        }

        for issue in [
            "２０２６-05-01",
            "2026-０５-01",
            "2026-05-０１",
            "2026－05-01",
        ] {
            assert_eq!(resolve_invoice_due_date(issue, ""), None, "{issue:?}");
        }
    }

    #[test]
    fn checks_large_year_and_fallback_upper_boundary() {
        assert_eq!(
            resolve_invoice_due_date("9999-11-30", ""),
            Some("9999-12-30".to_owned())
        );
        assert_eq!(resolve_invoice_due_date("9999-12-02", ""), None);
        assert_eq!(
            resolve_invoice_due_date("9999-12-30", "9999-12-31"),
            Some("9999-12-31".to_owned())
        );
    }

    #[test]
    fn matched_legacy_examples_cover_both_helpers() {
        assert_eq!(parse_invoice_amount_cents(" 12,34 "), Some(1234));
        assert_eq!(
            resolve_invoice_due_date("2024-01-30", ""),
            Some("2024-02-29".to_owned())
        );
        assert_eq!(
            resolve_invoice_due_date("2026-05-01", "2026-05-01"),
            Some("2026-05-01".to_owned())
        );
    }
}
