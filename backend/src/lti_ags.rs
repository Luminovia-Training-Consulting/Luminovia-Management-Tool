//! Pure, dependency-free parsing and claim construction for LTI AGS.

pub type Input = Vec<(&'static str, InputValue)>;

#[derive(Clone, PartialEq, Eq)]
pub enum InputValue {
    Text(String),
    Limit(u16),
}

pub const AGS_SCOPES: [&str; 4] = [
    "https://purl.imsglobal.org/spec/lti-ags/scope/lineitem",
    "https://purl.imsglobal.org/spec/lti-ags/scope/lineitem.readonly",
    "https://purl.imsglobal.org/spec/lti-ags/scope/result.readonly",
    "https://purl.imsglobal.org/spec/lti-ags/scope/score",
];
pub const ENDPOINT_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-ags/claim/endpoint";
const LIST_FIELDS: [&str; 5] = ["resource_link_id", "resource_id", "tag", "after", "limit"];
const RESULT_FIELDS: [&str; 3] = ["user_id", "after", "limit"];
const UUID_HYPHENS: [usize; 4] = [8, 13, 18, 23];

/// Parses already URL-decoded query key/value pairs. Unknown or differently-cased
/// keys are ignored, as in URLSearchParams.getAll for the recognized names.
pub fn read_input<'a>(pairs: &'a [(&'a str, &'a str)], results: bool) -> Option<Input> {
    let fields: &[&str] = if results {
        &RESULT_FIELDS
    } else {
        &LIST_FIELDS
    };
    let mut params = Vec::new();
    for key in fields {
        let mut values = pairs
            .iter()
            .copied()
            .filter(|(candidate, _)| candidate == key);
        let Some((_, input)) = values.next() else {
            continue;
        };
        if values.next().is_some()
            || input.encode_utf16().count() > 500
            || input.chars().any(|c| (c as u32) <= 0x1f || c == '\u{7f}')
        {
            return None;
        }
        if (*key == "after" || key.ends_with("_id") && *key != "resource_id") && !is_uuid(input) {
            return None;
        }
        if *key == "limit" {
            params.push((*key, InputValue::Limit(valid_limit(input)?)));
        } else {
            params.push((*key, InputValue::Text(input.to_owned())));
        }
    }
    Some(params)
}

fn valid_limit(value: &str) -> Option<u16> {
    if value.is_empty()
        || value.len() > 3
        || value.as_bytes()[0] == b'0'
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let number = value.parse::<u16>().ok()?;
    (number <= 200).then_some(number)
}

fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && UUID_HYPHENS.iter().all(|&i| bytes[i] == b'-')
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| UUID_HYPHENS.contains(&i) || b.is_ascii_hexdigit())
}

#[derive(Clone, Copy)]
pub struct Launch<'a> {
    pub id: &'a str,
    pub ags_enabled: bool,
    pub ags_lineitem: Option<&'a str>,
    /// None uses the four AGS service scopes; Some(empty) means no scopes.
    pub registration_scopes: Option<&'a [&'a str]>,
}

pub struct EndpointClaim {
    pub scope: Vec<&'static str>,
    pub lineitems: String,
    pub lineitem: Option<String>,
}

pub struct AgsClaims {
    pub endpoint: Option<EndpointClaim>,
}

/// Builds the optional AGS endpoint claim. Authorization remains a caller concern.
pub fn ags_claims(base: &str, launch: Launch<'_>) -> AgsClaims {
    if !launch.ags_enabled {
        return AgsClaims { endpoint: None };
    }
    let scope: Vec<_> = match launch.registration_scopes {
        None => AGS_SCOPES.to_vec(),
        Some(registered) => AGS_SCOPES
            .iter()
            .copied()
            .filter(|candidate| registered.contains(candidate))
            .collect(),
    };
    if scope.is_empty() {
        return AgsClaims { endpoint: None };
    }
    let lineitems = format!("{base}/ags/{}/lineitems", launch.id);
    let lineitem = launch
        .ags_lineitem
        .filter(|id| !id.is_empty())
        .map(|id| format!("{lineitems}/{id}"));
    AgsClaims {
        endpoint: Some(EndpointClaim {
            scope,
            lineitems,
            lineitem,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_unknown_and_case_mismatch_and_preserves_uuid_case() {
        let got = read_input(
            &[
                ("Limit", "bad"),
                ("other", "x"),
                ("after", "AABBCCDD-1234-5678-90ab-ABCDEF012345"),
            ],
            false,
        )
        .unwrap();
        assert!(
            matches!(got.iter().find(|(key, _)| *key == "after"), Some((_, InputValue::Text(value))) if value == "AABBCCDD-1234-5678-90ab-ABCDEF012345")
        );
    }

    #[test]
    fn fields_follow_recognized_order_not_query_or_lexical_order() {
        let got = read_input(
            &[
                ("limit", "20"),
                ("tag", "x"),
                ("resource_id", "r"),
                ("resource_link_id", "00000000-0000-0000-0000-000000000000"),
            ],
            false,
        )
        .unwrap();
        assert_eq!(
            got.iter().map(|(key, _)| *key).collect::<Vec<_>>(),
            ["resource_link_id", "resource_id", "tag", "limit"]
        );
    }

    #[test]
    fn recognized_duplicates_and_invalid_values_fail() {
        for raw in [
            vec![("tag", "a"), ("tag", "b")],
            vec![("limit", "0")],
            vec![("limit", "201")],
            vec![("after", "not-uuid")],
            vec![("tag", "x\u{7f}")],
        ] {
            assert!(read_input(&raw, false).is_none());
        }
    }

    #[test]
    fn utf16_length_and_limits_are_exact() {
        let five_hundred = "x".repeat(500);
        let five_hundred_two = "😀".repeat(251);
        assert!(read_input(&[("tag", &five_hundred)], false).is_some());
        assert!(read_input(&[("tag", &five_hundred_two)], false).is_none());
        for n in ["1", "99", "100", "200"] {
            assert!(read_input(&[("limit", n)], true).is_some());
        }
        for n in ["", "01", "000", "201", "+1", "1.0"] {
            assert!(read_input(&[("limit", n)], true).is_none());
        }
    }

    #[test]
    fn claims_respect_enabled_scopes_order_and_empty_lineitem() {
        let absent = ags_claims(
            "https://tool",
            Launch {
                id: "Dep",
                ags_enabled: true,
                ags_lineitem: Some(""),
                registration_scopes: None,
            },
        );
        let claim = absent.endpoint.unwrap();
        assert_eq!(claim.scope, AGS_SCOPES);
        assert_eq!(claim.lineitems, "https://tool/ags/Dep/lineitems");
        assert!(claim.lineitem.is_none());
        let restricted = ags_claims(
            "base",
            Launch {
                id: "id",
                ags_enabled: true,
                ags_lineitem: Some("item"),
                registration_scopes: Some(&[AGS_SCOPES[3], AGS_SCOPES[0]]),
            },
        )
        .endpoint
        .unwrap();
        assert_eq!(restricted.scope, vec![AGS_SCOPES[0], AGS_SCOPES[3]]);
        assert_eq!(
            restricted.lineitem.as_deref(),
            Some("base/ags/id/lineitems/item")
        );
        assert!(
            ags_claims(
                "base",
                Launch {
                    id: "id",
                    ags_enabled: false,
                    ags_lineitem: None,
                    registration_scopes: None
                }
            )
            .endpoint
            .is_none()
        );
        assert!(
            ags_claims(
                "base",
                Launch {
                    id: "id",
                    ags_enabled: true,
                    ags_lineitem: None,
                    registration_scopes: Some(&[])
                }
            )
            .endpoint
            .is_none()
        );
    }
}
