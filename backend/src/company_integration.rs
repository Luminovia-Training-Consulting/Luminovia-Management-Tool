//! Pure route and request decisions for the company integration HTTP handler.
//!
//! The HTTP caller performs the syntactic credential gate before supplying
//! request data. The persistence dispatcher remains authoritative for
//! credential validity, expiry, scope, role, and resource authorization. This
//! module has no credential fields, logging, transport, database, or role lookup.

use core::fmt;

/// HTTP method relevant to company-integration routing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Method {
    Get,
    Post,
    Other,
}

/// The selected operation after matching the complete supported path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    Courses,
    Enrol,
    Report,
}

/// Public route decision made before authentication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RouteDecision {
    NotFound,
    MethodNotAllowed { allow: &'static str },
    BrowserOriginDenied,
    Authenticate(Operation),
}

/// Matches the TypeScript route shape and preserves its route/method/origin
/// precedence. The caller must authenticate only after `Authenticate`.
pub fn decide_route(
    path: &str,
    method: Method,
    has_origin: bool,
    run_operation_available: bool,
) -> RouteDecision {
    let tail = path
        .strip_prefix("/functions/v1/company-integration")
        .or_else(|| path.strip_prefix("/company-integration"));
    let Some(tail) = tail else {
        return RouteDecision::NotFound;
    };
    let operation = match tail {
        "" => Operation::Courses,
        "/enrolments" => Operation::Enrol,
        "/participation" => Operation::Report,
        _ => return RouteDecision::NotFound,
    };
    if matches!(operation, Operation::Enrol | Operation::Report) && !run_operation_available {
        return RouteDecision::NotFound;
    }
    let expected = match operation {
        Operation::Courses | Operation::Report => Method::Get,
        Operation::Enrol => Method::Post,
    };
    if method != expected {
        return RouteDecision::MethodNotAllowed {
            allow: if expected == Method::Get {
                "GET"
            } else {
                "POST"
            },
        };
    }
    if has_origin {
        return RouteDecision::BrowserOriginDenied;
    }
    RouteDecision::Authenticate(operation)
}

/// Parsed query entry supplied by the HTTP adapter. Entries remain borrowed
/// from the parser's request-owned storage.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct QueryPair<'a> {
    pub name: &'a str,
    pub value: &'a str,
}

/// Convert the WHATWG URL `search` value to the enrolment query-presence bit.
/// URL `search` is empty for a bare `?`, but `?&&` has the non-empty value `&&`.
pub const fn has_nonempty_search(whatwg_url_search: &str) -> bool {
    !whatwg_url_search.is_empty()
}

/// Supported company-integration request after authentication and validation.
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum ValidatedRequest<'a> {
    Courses {
        limit: u8,
        after: Option<&'a str>,
    },
    Enrol {
        course_id: &'a str,
        participant_id: &'a str,
    },
    Report {
        course_id: &'a str,
    },
}

/// Render only the request kind in diagnostics; parsed identifiers are omitted.
impl fmt::Debug for ValidatedRequest<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Courses { .. } => "Courses { .. }",
            Self::Enrol { .. } => "Enrol { .. }",
            Self::Report { .. } => "Report { .. }",
        })
    }
}

/// Validation failures mapped by the transport to the stable generic API code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestError {
    InvalidQuery,
    InvalidRequest,
}

/// Validate request data after the caller's syntactic credential gate has
/// succeeded. The persistence dispatcher remains responsible for authoritative
/// credential, expiry, scope, role, and resource authorization decisions.
/// `body_fields` are decoded object entries. The adapter must preserve duplicate
/// keys so this validator can reject them; this is intentionally stricter than
/// the legacy handler's `JSON.parse` last-value-wins behavior. Both size values
/// count original request bytes, and the adapter must enforce the streaming
/// bound before parsing to prevent an oversized body allocation.
pub fn validate_request<'a>(
    operation: Operation,
    query: &[QueryPair<'a>],
    // Must reflect WHATWG URL.search: bare `?` is false; `?&&` is true.
    has_query_component: bool,
    content_type: Option<&str>,
    body_size: usize,
    // Optional declared original-byte size from Content-Length.
    declared_body_size: Option<usize>,
    body_fields: Option<&[(&'a str, &'a str)]>,
) -> Result<ValidatedRequest<'a>, RequestError> {
    match operation {
        Operation::Courses => validate_courses(query),
        Operation::Report => {
            if query.len() != 1
                || query[0].name != "course_id"
                || !crate::identifiers::is_uuid_lower(query[0].value)
            {
                return Err(RequestError::InvalidRequest);
            }
            Ok(ValidatedRequest::Report {
                course_id: query[0].value,
            })
        }
        Operation::Enrol => {
            if has_query_component
                || !query.is_empty()
                || !is_json(content_type)
                || body_size > 512
                || declared_body_size.is_some_and(|size| size > 512)
                || body_fields.is_none()
            {
                return Err(RequestError::InvalidRequest);
            }
            let fields = body_fields.expect("checked above");
            if fields.len() != 2 {
                return Err(RequestError::InvalidRequest);
            }
            let mut course_id = None;
            let mut participant_id = None;
            for &(name, value) in fields {
                match name {
                    "course_id" if course_id.is_none() => course_id = Some(value),
                    "participant_id" if participant_id.is_none() => participant_id = Some(value),
                    _ => return Err(RequestError::InvalidRequest),
                }
            }
            let (Some(course_id), Some(participant_id)) = (course_id, participant_id) else {
                return Err(RequestError::InvalidRequest);
            };
            if !crate::identifiers::is_uuid_lower(course_id) || !is_participant_id(participant_id) {
                return Err(RequestError::InvalidRequest);
            }
            Ok(ValidatedRequest::Enrol {
                course_id,
                participant_id,
            })
        }
    }
}

fn validate_courses<'a>(query: &[QueryPair<'a>]) -> Result<ValidatedRequest<'a>, RequestError> {
    let mut limit = None;
    let mut after = None;
    for pair in query {
        match pair.name {
            "limit" if limit.is_none() => limit = Some(pair.value),
            "after" if after.is_none() => after = Some(pair.value),
            _ => return Err(RequestError::InvalidQuery),
        }
    }
    let value = limit.unwrap_or("25");
    if value.is_empty() || value.len() > 2 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(RequestError::InvalidQuery);
    }
    let parsed: u8 = value.parse().expect("one or two ASCII digits");
    if !(1..=50).contains(&parsed) || (value.len() == 2 && parsed < 10) {
        return Err(RequestError::InvalidQuery);
    }
    let limit = parsed;
    let after = after;
    if after.is_some_and(|cursor| !crate::identifiers::is_uuid_lower(cursor)) {
        return Err(RequestError::InvalidQuery);
    }
    Ok(ValidatedRequest::Courses { limit, after })
}

fn is_json(content_type: Option<&str>) -> bool {
    content_type
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| {
            trim_ecmascript_whitespace(media).eq_ignore_ascii_case("application/json")
        })
}

/// ECMAScript String.trim whitespace set used by the legacy media type check.
/// Rust's `str::trim` differs for U+FEFF and U+0085, so spell out the set.
fn trim_ecmascript_whitespace(value: &str) -> &str {
    let is_trim_char = |character: char| {
        matches!(
            character,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    };
    value.trim_matches(is_trim_char)
}

pub(crate) fn is_participant_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 27
        && bytes[0..2] == *b"LV"
        && [2, 7, 12, 17, 22].iter().all(|i| bytes[*i] == b'-')
        && bytes.iter().enumerate().all(|(i, b)| {
            matches!(i, 0 | 1 | 2 | 7 | 12 | 17 | 22)
                || b.is_ascii_digit()
                || (b'A'..=b'F').contains(b)
        })
}

/// Safe externally visible status classes returned by the persistence caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResultStatus {
    Ok,
    Denied,
    RateLimited,
    NotFound,
    Conflict,
    InvalidRequest,
    Outage,
}

/// Generic response status mapping; internal error text and credentials never
/// enter this mapping or its output.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResponseStatus {
    pub http: u16,
    pub error: Option<&'static str>,
    pub retry_after: Option<&'static str>,
}

impl RequestError {
    /// Return the legacy generic client response for a validated-input error.
    pub const fn response_status(self) -> ResponseStatus {
        match self {
            Self::InvalidQuery => ResponseStatus {
                http: 400,
                error: Some("invalid_query"),
                retry_after: None,
            },
            Self::InvalidRequest => ResponseStatus {
                http: 400,
                error: Some("invalid_request"),
                retry_after: None,
            },
        }
    }
}

pub const fn map_result(status: ResultStatus) -> ResponseStatus {
    match status {
        ResultStatus::Ok => ResponseStatus {
            http: 200,
            error: None,
            retry_after: None,
        },
        ResultStatus::Denied => ResponseStatus {
            http: 401,
            error: Some("invalid_credential"),
            retry_after: None,
        },
        ResultStatus::RateLimited => ResponseStatus {
            http: 429,
            error: Some("rate_limited"),
            retry_after: Some("60"),
        },
        ResultStatus::NotFound => ResponseStatus {
            http: 404,
            error: Some("not_found"),
            retry_after: None,
        },
        ResultStatus::Conflict => ResponseStatus {
            http: 409,
            error: Some("enrolment_unavailable"),
            retry_after: None,
        },
        ResultStatus::InvalidRequest => ResponseStatus {
            http: 400,
            error: Some("invalid_request"),
            retry_after: None,
        },
        ResultStatus::Outage => ResponseStatus {
            http: 503,
            error: Some("integration_unavailable"),
            retry_after: None,
        },
    }
}

#[cfg(test)]
mod tests {
    //! In-memory fixtures characterize the legacy handler's observable route,
    //! validation and safe status decisions without credentials or services.
    use super::*;

    const ID: &str = "9c0c48a1-8bde-41d4-835a-f66a4cfbe378";
    const PARTICIPANT: &str = "LV-1111-2222-3333-4444-5555";

    #[test]
    fn route_precedence_is_before_authentication() {
        assert_eq!(
            decide_route("/other", Method::Post, true, true),
            RouteDecision::NotFound
        );
        assert_eq!(
            decide_route("/company-integration", Method::Post, true, true),
            RouteDecision::MethodNotAllowed { allow: "GET" }
        );
        assert_eq!(
            decide_route("/company-integration", Method::Get, true, true),
            RouteDecision::BrowserOriginDenied
        );
        assert_eq!(
            decide_route(
                "/functions/v1/company-integration/enrolments",
                Method::Post,
                false,
                true
            ),
            RouteDecision::Authenticate(Operation::Enrol)
        );
        assert_eq!(
            decide_route(
                "/company-integration/participation/",
                Method::Get,
                false,
                true
            ),
            RouteDecision::NotFound
        );
        // The adapter supplies the nonempty WHATWG URL.search value.
        assert!(!has_nonempty_search("")); // bare `?`
        assert!(has_nonempty_search("&&")); // `?&&`
    }

    #[test]
    fn course_paging_defaults_and_rejects_duplicate_or_invalid_parameters() {
        assert_eq!(
            validate_request(Operation::Courses, &[], false, None, 0, None, None),
            Ok(ValidatedRequest::Courses {
                limit: 25,
                after: None
            })
        );
        let query = [
            QueryPair {
                name: "limit",
                value: "50",
            },
            QueryPair {
                name: "after",
                value: ID,
            },
        ];
        assert_eq!(
            validate_request(Operation::Courses, &query, true, None, 0, None, None),
            Ok(ValidatedRequest::Courses {
                limit: 50,
                after: Some(ID)
            })
        );
        let duplicate = [
            QueryPair {
                name: "limit",
                value: "1",
            },
            QueryPair {
                name: "limit",
                value: "2",
            },
        ];
        assert_eq!(
            validate_request(Operation::Courses, &duplicate, true, None, 0, None, None),
            Err(RequestError::InvalidQuery)
        );
        for value in ["0", "00", "51", "+1", "1.0"] {
            assert_eq!(
                validate_request(
                    Operation::Courses,
                    &[QueryPair {
                        name: "limit",
                        value
                    }],
                    true,
                    None,
                    0,
                    None,
                    None
                ),
                Err(RequestError::InvalidQuery)
            );
        }
    }

    #[test]
    fn report_requires_one_unique_strict_course_id() {
        let query = [QueryPair {
            name: "course_id",
            value: ID,
        }];
        assert_eq!(
            validate_request(Operation::Report, &query, true, None, 0, None, None),
            Ok(ValidatedRequest::Report { course_id: ID })
        );
        assert_eq!(
            validate_request(
                Operation::Report,
                &[query[0], query[0]],
                true,
                None,
                0,
                None,
                None
            ),
            Err(RequestError::InvalidRequest)
        );
        assert_eq!(
            validate_request(
                Operation::Report,
                &[QueryPair {
                    name: "course_id",
                    value: "9C0C48A1-8BDE-41D4-835A-F66A4CFBE378"
                }],
                true,
                None,
                0,
                None,
                None
            ),
            Err(RequestError::InvalidRequest)
        );
    }

    #[test]
    fn enrolment_requires_exact_fields_content_type_and_bounded_body() {
        let fields = [("course_id", ID), ("participant_id", PARTICIPANT)];
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                false,
                Some("application/json; charset=utf-8"),
                512,
                Some(512),
                Some(&fields)
            ),
            Ok(ValidatedRequest::Enrol {
                course_id: ID,
                participant_id: PARTICIPANT
            })
        );
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                false,
                Some("text/json"),
                20,
                None,
                Some(&fields)
            ),
            Err(RequestError::InvalidRequest)
        );
        assert!(is_json(Some("\u{feff}application/json\u{feff}")));
        assert!(!is_json(Some("\u{0085}application/json\u{0085}")));
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                false,
                Some("application/json"),
                513,
                None,
                Some(&fields)
            ),
            Err(RequestError::InvalidRequest)
        );
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                true,
                Some("application/json"),
                10,
                None,
                Some(&fields)
            ),
            Err(RequestError::InvalidRequest)
        );
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                false,
                Some("application/json"),
                10,
                Some(513),
                Some(&fields)
            ),
            Err(RequestError::InvalidRequest)
        );
        let extra = [
            ("course_id", ID),
            ("participant_id", PARTICIPANT),
            ("status", "completed"),
        ];
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                false,
                Some("application/json"),
                100,
                None,
                Some(&extra)
            ),
            Err(RequestError::InvalidRequest)
        );
        let duplicate = [("course_id", ID), ("course_id", ID)];
        assert_eq!(
            validate_request(
                Operation::Enrol,
                &[],
                false,
                Some("application/json"),
                100,
                None,
                Some(&duplicate)
            ),
            Err(RequestError::InvalidRequest)
        );
    }

    #[test]
    fn operation_results_have_generic_safe_http_mappings() {
        assert_eq!(
            RequestError::InvalidQuery.response_status().error,
            Some("invalid_query")
        );
        assert_eq!(
            RequestError::InvalidRequest.response_status().error,
            Some("invalid_request")
        );
        assert_eq!(
            map_result(ResultStatus::RateLimited),
            ResponseStatus {
                http: 429,
                error: Some("rate_limited"),
                retry_after: Some("60")
            }
        );
        assert_eq!(
            map_result(ResultStatus::Conflict).error,
            Some("enrolment_unavailable")
        );
        assert_eq!(
            map_result(ResultStatus::Outage).error,
            Some("integration_unavailable")
        );
        assert_eq!(
            map_result(ResultStatus::Denied).error,
            Some("invalid_credential")
        );
    }
}
