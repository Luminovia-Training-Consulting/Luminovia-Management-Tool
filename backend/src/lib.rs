//! Application rules and typed data access for the native portal.
//! Optional transports use separate scoped logins for reads and commands.

#[cfg(feature = "openapi")]
pub mod accounts_openapi;

#[cfg(feature = "http-server")]
pub mod problem;

#[cfg(feature = "http-server")]
/// Fixed public error fields shared by the API router and its middleware.
#[derive(serde::Serialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
pub struct ErrorBody {
    pub code: &'static str,
    pub request_id: u64,
}

pub mod account_scopes {
    //! Pure counterpart of private.normalise_account_api_scopes in migration
    //! 20261210180100. A normalised set describes input only. PostgreSQL retains
    //! current actor and target checks, locks, expected-scope comparisons, grants,
    //! credential issuance and revocation, and audit writes.

    use std::fmt;

    const READ: &str = "planning.read";
    const WRITE: &str = "planning.write";

    /// The adapter must preserve SQL NULL, array rank and nullable elements.
    /// PostgreSQL reports no rank for an empty array. A non-default lower bound
    /// on a one-dimensional array is immaterial because SQL rebuilds the result.
    #[derive(Clone, Copy)]
    pub enum ScopeArray<'a> {
        Null,
        Empty,
        OneDimensional(&'a [Option<&'a str>]),
        Multidimensional,
    }

    /// The four distinct input sets. Write does not implicitly include read.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum AccountApiScopes {
        Empty,
        Read,
        Write,
        ReadWrite,
    }

    impl AccountApiScopes {
        /// Return the SQL helper's canonical ordering without retaining input text.
        pub const fn names(self) -> &'static [&'static str] {
            match self {
                Self::Empty => &[],
                Self::Read => &[READ],
                Self::Write => &[WRITE],
                Self::ReadWrite => &[READ, WRITE],
            }
        }
    }

    /// All invalid inputs map to PostgreSQL invalid_parameter_value. Never echo
    /// unknown caller-supplied values in an error.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub struct InvalidScopes;

    impl InvalidScopes {
        pub const SQLSTATE: &'static str = "22023";
    }

    impl fmt::Display for InvalidScopes {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("invalid_parameter_value")
        }
    }

    impl std::error::Error for InvalidScopes {}

    /// Match exactly the valid text arrays, rejecting duplicates before any
    /// deduplication, trimming or case conversion could change the request.
    ///
    /// set_account_api_access accepts an empty set and skips this helper for a
    /// NULL expected value. issue_account_api_token separately rejects an empty
    /// result. Neither caller's policy is part of this shared normalisation.
    pub fn normalise_account_api_scopes(
        input: ScopeArray<'_>,
    ) -> Result<AccountApiScopes, InvalidScopes> {
        use AccountApiScopes::{Empty, Read, ReadWrite, Write};
        match input {
            ScopeArray::Null | ScopeArray::Multidimensional => Err(InvalidScopes),
            ScopeArray::Empty | ScopeArray::OneDimensional([]) => Ok(Empty),
            ScopeArray::OneDimensional([Some(READ)]) => Ok(Read),
            ScopeArray::OneDimensional([Some(WRITE)]) => Ok(Write),
            ScopeArray::OneDimensional([Some(READ), Some(WRITE)] | [Some(WRITE), Some(READ)]) => {
                Ok(ReadWrite)
            }
            ScopeArray::OneDimensional(_) => Err(InvalidScopes),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// SQL NULL is distinct from an empty set, including the no-rank empty
        /// representation. A multidimensional array must never be flattened.
        #[test]
        fn distinguishes_null_empty_and_multidimensional_arrays() {
            for input in [ScopeArray::Null, ScopeArray::Multidimensional] {
                assert_eq!(normalise_account_api_scopes(input), Err(InvalidScopes));
            }
            for input in [ScopeArray::Empty, ScopeArray::OneDimensional(&[])] {
                let result = normalise_account_api_scopes(input).unwrap();
                assert_eq!(result, AccountApiScopes::Empty);
                assert!(result.names().is_empty());
            }
            assert_eq!(InvalidScopes::SQLSTATE, "22023");
        }

        /// Exercise every nonempty valid ordering, including write by itself.
        #[test]
        fn returns_distinct_scopes_in_read_then_write_order() {
            let read = Some("planning.read");
            let write = Some("planning.write");
            let normalise = |values: &[Option<&str>]| {
                normalise_account_api_scopes(ScopeArray::OneDimensional(values)).unwrap()
            };
            assert_eq!(normalise(&[read]).names(), ["planning.read"]);
            assert_eq!(normalise(&[write]).names(), ["planning.write"]);
            for pair in [[read, write], [write, read]] {
                let result = normalise(&pair);
                assert_eq!(result, AccountApiScopes::ReadWrite);
                assert_eq!(result.names(), ["planning.read", "planning.write"]);
            }
        }

        /// A valid element must not rescue a duplicate, a NULL or an extra entry.
        #[test]
        fn rejects_duplicates_null_elements_and_excess_cardinality() {
            let read = Some("planning.read");
            let write = Some("planning.write");
            for values in [
                &[None][..],
                &[None, read],
                &[write, None],
                &[None, None],
                &[read, read],
                &[write, write],
                &[read, write, read],
            ] {
                assert_eq!(
                    normalise_account_api_scopes(ScopeArray::OneDimensional(values)),
                    Err(InvalidScopes)
                );
            }
        }

        /// The allowlist is exact even in a two-element array.
        #[test]
        fn rejects_unknown_case_changed_and_padded_names() {
            for name in [
                "",
                "planning",
                "planning.admin",
                "Planning.read",
                "planning.WRITE",
                " planning.read",
                "planning.write ",
                "planning.read\n",
                "planning.ｒead",
            ] {
                let unknown = Some(name);
                for values in [
                    &[unknown][..],
                    &[unknown, Some(WRITE)],
                    &[Some(READ), unknown],
                ] {
                    assert_eq!(
                        normalise_account_api_scopes(ScopeArray::OneDimensional(values)),
                        Err(InvalidScopes)
                    );
                }
            }
        }
    }
}
pub mod attendance_csv;
pub mod bearer {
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
}
pub mod calendar_feed;
#[cfg(feature = "finance-db")]
pub mod canonical_json {
    //! Canonical ASCII-escaped JSON serialization and SHA-256 digest helpers.

    use crate::hex::sha256_hex;
    use serde_json::Value;
    use std::collections::BTreeMap;

    fn canonical_json_push_str(out: &mut String, text: &str) {
        out.push('"');
        for ch in text.chars() {
            match ch {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\x08' => out.push_str("\\b"),
                '\x0c' => out.push_str("\\f"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {
                    out.push_str(&format!("\\u{:04x}", c as u32));
                }
                c if c.is_ascii() => out.push(c),
                c => {
                    let mut buf = [0u16; 2];
                    for unit in c.encode_utf16(&mut buf) {
                        out.push_str(&format!("\\u{unit:04x}"));
                    }
                }
            }
        }
        out.push('"');
    }

    fn canonical_json_write(out: &mut String, value: &Value) {
        match value {
            Value::Null => out.push_str("null"),
            Value::Bool(v) => out.push_str(if *v { "true" } else { "false" }),
            Value::Number(n) => out.push_str(&n.to_string()),
            Value::String(s) => canonical_json_push_str(out, s),
            Value::Array(items) => {
                out.push('[');
                for (idx, item) in items.iter().enumerate() {
                    if idx > 0 {
                        out.push(',');
                    }
                    canonical_json_write(out, item);
                }
                out.push(']');
            }
            Value::Object(map) => {
                out.push('{');
                let sorted: BTreeMap<&str, &Value> =
                    map.iter().map(|(k, v)| (k.as_str(), v)).collect();
                for (idx, (k, v)) in sorted.into_iter().enumerate() {
                    if idx > 0 {
                        out.push(',');
                    }
                    canonical_json_push_str(out, k);
                    out.push(':');
                    canonical_json_write(out, v);
                }
                out.push('}');
            }
        }
    }

    /// Produce canonical JSON matching Python's
    /// `json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False)`.
    pub fn canonical_json_string(value: &Value) -> String {
        let mut out = String::new();
        canonical_json_write(&mut out, value);
        out
    }

    /// Return the lowercase SHA-256 hex digest of [`canonical_json_string`].
    pub fn canonical_digest(value: &Value) -> String {
        sha256_hex(canonical_json_string(value).as_bytes())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use serde_json::json;

        #[test]
        fn canonical_digest_matches_python_ensure_ascii_true() {
            let val = json!([
                {"version": "20261214120000", "sha256": sha256_hex("SELECT 1;\r\n-- ä\n".as_bytes())},
                {"version": "20261214120001", "sha256": sha256_hex("SELECT 2;".as_bytes())},
            ]);
            assert_eq!(
                canonical_digest(&val),
                "88c7b525b4632043f8daf3dbb8bc72786d15dd7278fb1049c8498d1e2bc88f3b"
            );
            let emoji = json!({"label": "ä😀"});
            assert_eq!(
                canonical_json_string(&emoji),
                r#"{"label":"\u00e4\ud83d\ude00"}"#
            );
        }
    }
}
#[cfg(feature = "finance-db")]
pub mod chat_retention {
    //! Common elapsed-time policy for room settings, archived reads and deletion.
    //! Retention is not a local-day rule. A DST change never shifts the deadline.
    use jiff::{SignedDuration, Timestamp};

    pub const PERIODS: [i32; 4] = [0, 8, 168, 336];

    #[derive(Clone, Copy)]
    pub struct Retention {
        hours: i32,
        since: Option<Timestamp>,
    }

    impl Retention {
        pub fn at(observed: Timestamp, hours: i32) -> Option<Self> {
            if !PERIODS.contains(&hours) {
                return None;
            }
            let since = if hours == 0 {
                None
            } else {
                Some(
                    observed
                        .checked_sub(SignedDuration::from_hours(i64::from(hours)))
                        .ok()?,
                )
            };
            Some(Self { hours, since })
        }
        pub fn expired(self, created: Timestamp) -> bool {
            self.since.is_some_and(|at| created <= at)
        }
        pub fn boundary(self) -> String {
            self.since
                .map(|t| t.to_string())
                .unwrap_or_else(|| "-infinity".into())
        }
        pub fn hours(self) -> i32 {
            self.hours
        }
    }
}
pub mod company_integration;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
pub mod company_webhook_queue;
#[cfg(feature = "finance-db")]
pub mod company_webhook_round;
#[cfg(feature = "contract-review")]
pub mod contract_review;
pub mod course_price_import;
#[cfg(feature = "finance-db")]
pub mod dashboard;
pub mod deletion_worker;
#[cfg(feature = "finance-db")]
pub mod document_lines;
#[path = "bin/common/edge_inputs.rs"]
pub mod edge_inputs;
#[cfg(feature = "finance-db")]
#[path = "bin/common/exam_papers.rs"]
pub mod exam_papers;
pub mod file_verification;
pub mod forecast_inputs;
#[cfg(feature = "finance-db")]
pub mod forecast_wire;
pub mod framework_payment {
    //! Calculates candidate payment dates for reviewer-confirmed framework use.
    //!
    //! The caller verifies that the framework applies. This module performs pure
    //! calendar calculations for review.

    use crate::invoice_submission::calendar_deadline;

    /// Candidate deadlines in canonical `YYYY-MM-DD` form when available.
    #[derive(Clone, Debug, Eq, PartialEq)]
    #[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
    pub struct FrameworkPaymentDates {
        /// Legacy lexical order of the service inputs, including malformed dates.
        pub valid_order: bool,
        /// First delivery plus 30 days, shown only when strictly before the final date.
        pub interim: Option<String>,
        /// Last agreed service date plus 14 days, gated by the first delivery deadline.
        pub final_date: Option<String>,
        /// Customer receipt plus 14 days, independent of the service dates.
        pub customer: Option<String>,
        /// Correct invoice receipt plus 30 days, independent of the other dates.
        pub short_notice: Option<String>,
    }

    /// Mirrors the browser's framework payment-date calculation.
    ///
    /// An empty service input passes the order check. Nonempty inputs compare in
    /// ECMAScript UTF-16 code-unit order, including malformed date strings. Rust
    /// `&str` represents Unicode scalar sequences, which exclude lone surrogates.
    pub fn framework_payment_dates(
        first_delivered: &str,
        last_agreed: &str,
        customer_receipt: &str,
        correct_invoice: &str,
    ) -> FrameworkPaymentDates {
        let possible_interim = calendar_deadline(first_delivered, 30);
        let valid_order = first_delivered.is_empty()
            || last_agreed.is_empty()
            || first_delivered
                .encode_utf16()
                .cmp(last_agreed.encode_utf16())
                .is_le();

        let final_date = if valid_order && possible_interim.is_some() {
            calendar_deadline(last_agreed, 14)
        } else {
            None
        };

        // Canonical date strings sort chronologically within the supported range.
        let interim = possible_interim.filter(|candidate| {
            final_date
                .as_ref()
                .is_some_and(|final_date| candidate < final_date)
        });

        FrameworkPaymentDates {
            valid_order,
            interim,
            final_date,
            customer: calendar_deadline(customer_receipt, 14),
            short_notice: calendar_deadline(correct_invoice, 30),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::framework_payment_dates;

        /// A final deadline on or before the interim candidate suppresses the interim.
        #[test]
        fn suppresses_interim_when_final_is_earlier_or_equal() {
            for (last_agreed, expected_final) in
                [("2026-10-29", "2026-11-12"), ("2026-10-30", "2026-11-13")]
            {
                let dates = framework_payment_dates("2026-10-14", last_agreed, "", "");

                assert!(dates.valid_order);
                assert_eq!(dates.final_date.as_deref(), Some(expected_final));
                assert_eq!(dates.interim, None);
                assert_eq!(dates.customer, None);
                assert_eq!(dates.short_notice, None);
            }
        }

        /// The four deadlines can coexist across month, leap-day, and year boundaries.
        #[test]
        fn calculates_all_four_deadlines() {
            let dates =
                framework_payment_dates("2026-10-14", "2026-11-04", "2026-12-20", "2024-01-30");

            assert!(dates.valid_order);
            assert_eq!(dates.interim.as_deref(), Some("2026-11-13"));
            assert_eq!(dates.final_date.as_deref(), Some("2026-11-18"));
            assert_eq!(dates.customer.as_deref(), Some("2027-01-03"));
            assert_eq!(dates.short_notice.as_deref(), Some("2024-02-29"));
        }

        /// Reversing the service dates suppresses only the service deadlines.
        #[test]
        fn keeps_receipt_deadlines_independent_of_service_order() {
            let dates =
                framework_payment_dates("2026-11-04", "2026-11-03", "2026-11-05", "2026-02-29");

            assert!(!dates.valid_order);
            assert_eq!(dates.interim, None);
            assert_eq!(dates.final_date, None);
            assert_eq!(dates.customer.as_deref(), Some("2026-11-19"));
            assert_eq!(dates.short_notice, None);

            let dates =
                framework_payment_dates("2026-11-04", "2026-11-03", "1900-02-29", "2000-02-29");

            assert_eq!(dates.customer, None);
            assert_eq!(dates.short_notice.as_deref(), Some("2000-03-30"));
        }

        /// The order check handles missing service dates before date validation.
        #[test]
        fn waits_for_both_service_dates() {
            for (first_delivered, last_agreed) in [("", "2026-11-03"), ("2026-11-03", "")] {
                let dates = framework_payment_dates(
                    first_delivered,
                    last_agreed,
                    "9999-12-31",
                    "0000-01-01",
                );

                assert!(dates.valid_order);
                assert_eq!(dates.interim, None);
                assert_eq!(dates.final_date, None);
                assert_eq!(dates.customer, None);
                assert_eq!(dates.short_notice, None);
            }
        }

        /// A supplementary character sorts before U+E000 by its leading code unit.
        #[test]
        fn compares_malformed_service_inputs_in_utf16_order() {
            let supplementary = "\u{10000}";
            let private_use = "\u{E000}";

            assert!(framework_payment_dates(supplementary, private_use, "", "").valid_order);
            assert!(!framework_payment_dates(private_use, supplementary, "", "").valid_order);

            let dates = framework_payment_dates("2026-02-30", "2026-03-01", "", "");
            assert!(dates.valid_order);
            assert_eq!(dates.final_date, None);
            assert_eq!(dates.interim, None);
        }

        /// Each failed service deadline suppresses both service outputs. Receipt
        /// deadlines can still reach the last supported day.
        #[test]
        fn enforces_the_upper_date_boundary() {
            // The first delivery plus 30 days overflows. The last agreed date plus
            // 14 days would still fit.
            let dates =
                framework_payment_dates("9999-12-02", "9999-12-02", "9999-12-17", "9999-12-01");

            assert!(dates.valid_order);
            assert_eq!(dates.interim, None);
            assert_eq!(dates.final_date, None);
            assert_eq!(dates.customer.as_deref(), Some("9999-12-31"));
            assert_eq!(dates.short_notice.as_deref(), Some("9999-12-31"));

            // The interim candidate fits. The final candidate crosses into year 10000.
            let dates =
                framework_payment_dates("9999-11-01", "9999-12-18", "9999-12-18", "9999-12-02");

            assert!(dates.valid_order);
            assert_eq!(dates.interim, None);
            assert_eq!(dates.final_date, None);
            assert_eq!(dates.customer, None);
            assert_eq!(dates.short_notice, None);
        }
    }
}
pub mod hex;
pub mod identifiers;
pub mod invoice_ledger;
pub mod invoice_overview;
#[cfg(feature = "finance-db")]
pub mod invoice_repository;
#[cfg(feature = "finance-db")]
pub mod invoice_snapshot;
pub mod invoice_submission;
pub mod job_source;
pub mod lti_ags;
#[cfg(feature = "finance-db")]
pub mod mail_notice_assembly;
pub mod mail_notice_copy;
#[cfg(feature = "finance-db")]
pub mod mail_notice_delivery;
#[cfg(feature = "finance-db")]
pub mod mail_notice_message;
#[cfg(feature = "finance-db")]
pub mod mail_notice_offer;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
pub mod mail_notice_queue;
#[cfg(feature = "finance-db")]
pub mod mail_notice_relay;
#[cfg(feature = "finance-db")]
pub mod mail_notice_round;
#[cfg(feature = "finance-db")]
pub mod mail_smtp_transport;
#[path = "bin/common/native_inputs.rs"]
pub mod native_inputs;
pub mod platform_split;
pub mod portal_route;
pub mod qualification_passport;
#[cfg(feature = "finance-db")]
pub mod removal_identity {
    //! Bind a removal receipt to a single GoTrue account incarnation. Only the
    //! canonical UUID and creation instant enter the digest. Email is mutable.
    use sha2::{Digest, Sha256};

    pub fn fingerprint(target: &str, microseconds: i64) -> String {
        let hash = Sha256::digest(format!("{target}:{microseconds}").as_bytes());
        crate::hex::encode_lower(&hash)
    }
}
#[path = "bin/common/retired_inputs.rs"]
pub mod retired_inputs;
#[cfg(feature = "finance-db")]
pub mod single_capacity_sql {
    //! Fixed statement identities shared by the command worker and grant installer.
    //! Every source view already authorizes its own operation and target.
    macro_rules! sources {
    ($($kind:ident => $view:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub enum Source { $($kind),+ }
        impl Source {
            pub fn retained_query(self, job: &str) -> sea_query::SelectStatement {
                use sea_query::{Expr, ExprTrait, Query};
                let table = match self {$(Self::$kind => concat!("retained_", $view)),+};
                Query::select()
                    .column("occupied")
                    .from(("private", table))
                    .and_where(Expr::col("job_id").eq(Expr::val(job.to_owned()).cast_as("text").cast_as("uuid")))
                    .limit(50_001)
                    .take()
            }
            // Exact prior wire signature for upgrading the reader view.
            pub const fn lookup(self)-> &'static str {
                match self {$(Self::$kind => concat!("select occupied from private.retained_",$view," where job_id=$1::text::uuid limit 50001")),+}
            }
            pub const ALL: &'static [(Self,&'static str)] = &[$((Self::$kind,$view)),+];
        }
    };
}
    sources! {
        Academy => "academy_staff_position",
        Allocate => "allocate_jobs",
        Correct => "correct_jobs",
        Dispatch => "dispatch_write_jobs",
        Edit => "lifecycle_offer",
        Match => "market_write_jobs",
        Publish => "market_write_offers",
        Release => "release_write_jobs",
        Replan => "replan_jobs",
        Training => "block_edit_jobs",
    }
}
pub mod sql_lex {
    //! PostgreSQL SQL lexical stripping for migration safety checks.

    fn dollar_delimiter_len(bytes: &[u8]) -> Option<usize> {
        if bytes.first() != Some(&b'$') {
            return None;
        }
        if bytes.get(1) == Some(&b'$') {
            return Some(2);
        }
        let first = *bytes.get(1)?;
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return None;
        }
        let mut pos = 2;
        while pos < bytes.len() {
            let b = bytes[pos];
            if b == b'$' {
                return Some(pos + 1);
            }
            if !(b.is_ascii_alphanumeric() || b == b'_') {
                return None;
            }
            pos += 1;
        }
        None
    }

    /// Remove SQL comments and string/quoted-identifier literals while retaining
    /// executable statement tokens.
    pub fn visible_sql(source: &str) -> Result<String, &'static str> {
        let bytes = source.as_bytes();
        let mut result = String::with_capacity(source.len());
        let mut index = 0usize;
        while index < bytes.len() {
            if bytes[index..].starts_with(b"--") {
                match bytes[index + 2..].iter().position(|&b| b == b'\n') {
                    Some(offset) => index += 2 + offset,
                    None => index = bytes.len(),
                }
                result.push(' ');
            } else if bytes[index..].starts_with(b"/*") {
                let mut depth = 1usize;
                index += 2;
                while index < bytes.len() && depth > 0 {
                    if bytes[index..].starts_with(b"/*") {
                        depth += 1;
                        index += 2;
                    } else if bytes[index..].starts_with(b"*/") {
                        depth -= 1;
                        index += 2;
                    } else {
                        let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                        index += ch_len;
                    }
                }
                if depth > 0 {
                    return Err("invalid_migration_sql");
                }
                result.push(' ');
            } else if matches!(bytes[index], b'"' | b'\'') {
                let quote = bytes[index];
                let escaped = quote == b'\''
                    && index > 0
                    && matches!(bytes[index - 1], b'E' | b'e')
                    && (index < 2 || {
                        let prev = source[..index - 1].chars().next_back();
                        prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                    });
                index += 1;
                let mut closed = false;
                while index < bytes.len() {
                    if bytes[index] == quote {
                        if index + 1 < bytes.len() && bytes[index + 1] == quote {
                            index += 2;
                            continue;
                        }
                        index += 1;
                        closed = true;
                        break;
                    }
                    if bytes[index] == b'\\' && escaped {
                        if index + 1 >= bytes.len() {
                            return Err("invalid_migration_sql");
                        }
                        index += 1;
                        let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                        index += ch_len;
                    } else {
                        let ch_len = source[index..].chars().next().map_or(1, char::len_utf8);
                        index += ch_len;
                    }
                }
                if !closed {
                    return Err("invalid_migration_sql");
                }
                result.push(' ');
            } else if bytes[index] == b'$'
                && (index == 0 || {
                    let prev = source[..index].chars().next_back();
                    prev.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '$'))
                })
                && let Some(delim_len) = dollar_delimiter_len(&bytes[index..])
            {
                let delimiter = &source[index..index + delim_len];
                let search_start = index + delim_len;
                let Some(offset) = source[search_start..].find(delimiter) else {
                    return Err("invalid_migration_sql");
                };
                index = search_start + offset + delim_len;
                result.push(' ');
            } else {
                let ch = source[index..]
                    .chars()
                    .next()
                    .ok_or("invalid_migration_sql")?;
                result.push(ch);
                index += ch.len_utf8();
            }
        }
        Ok(result)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn visible_sql_strips_comments_and_all_postgres_string_forms() {
            let sql =
                "SELECT 'a''b', E'c\\'d', $tag$x;y$tag$, \"col\" -- cmt\n /* a /* b */ c */ ;";
            assert_eq!(visible_sql(sql).unwrap(), "SELECT  , E ,  ,    \n   ;");
        }

        #[test]
        fn visible_sql_rejects_unterminated_literals_and_comments() {
            for bad in ["/* unclosed", "'unclosed", "E'\\", "$tag$unclosed"] {
                assert_eq!(visible_sql(bad), Err("invalid_migration_sql"));
            }
        }
    }
}
pub mod sysutil;
pub mod tar_read;
pub mod teaching_price;
#[cfg(feature = "finance-db")]
#[path = "bin/common/training_dao.rs"]
pub mod training_dao;
#[cfg(feature = "finance-db")]
pub mod transaction_dao;
#[cfg(feature = "ts-bindings")]
pub mod ts_contracts;
pub mod upload_lease;
pub mod upload_policy;
pub mod website_enquiry;
#[cfg(feature = "finance-db")]
pub mod website_enquiry_auth;
#[cfg(feature = "finance-db")]
pub mod website_enquiry_http;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
pub mod website_enquiry_listener;
#[cfg(feature = "finance-db")]
pub mod website_enquiry_worker;
#[cfg(all(feature = "finance-db", target_os = "linux"))]
mod worker_ipc;
