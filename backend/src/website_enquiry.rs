//! Borrowed, side-effect-free validation for public website enquiry input.
//!
//! The caller supplies the same time-zone recognition policy as its runtime's
//! internationalization implementation. No fallback zone is assumed here.
//! The borrowed `&str` boundary represents Unicode scalar values; escaped lone
//! UTF-16 surrogates accepted by JavaScript's JSON parser cannot be represented
//! here and must be rejected by the caller's JSON adapter.

use std::borrow::Cow;
use std::collections::BTreeMap;

const FIELDS: [&str; 12] = [
    "company_name",
    "contact_name",
    "email",
    "phone",
    "topic",
    "message",
    "preferred_dates",
    "duration",
    "delivery_type",
    "time_zone",
    "locale",
    "privacy_notice_version",
];

#[derive(Clone, Copy, PartialEq)]
pub enum JsonValue<'a> {
    String(&'a str),
    Boolean(bool),
    Other,
}

/// A JSON object represented as borrowed keys and values.
pub type Object<'a> = BTreeMap<&'a str, JsonValue<'a>>;

#[derive(Clone, PartialEq)]
pub struct Validated<'a> {
    pub submission: &'a str,
    pub payload: Payload<'a>,
}

#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "finance-db", derive(serde::Serialize))]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "WebsiteEnquiryPayload"))]
pub struct Payload<'a> {
    pub company_name: &'a str,
    pub contact_name: &'a str,
    pub email: Cow<'a, str>,
    pub phone: &'a str,
    pub topic: &'a str,
    pub message: &'a str,
    pub preferred_dates: &'a str,
    pub duration: &'a str,
    pub delivery_type: &'a str,
    pub time_zone: &'a str,
    pub locale: &'a str,
    pub privacy_notice_version: &'a str,
    pub consent: bool,
}
/// Validate fields and ask the injected runtime predicate whether the exact zone
/// is accepted. Strings are borrowed from the parsed input; no identity fields
/// or unknown properties survive validation.
pub fn validated_input<'a>(
    input: &Object<'a>,
    accepts_time_zone: impl FnOnce(&str) -> bool,
) -> Option<Validated<'a>> {
    for key in input.keys() {
        if !FIELDS.contains(key) && !matches!(*key, "submission_id" | "consent" | "website") {
            return None;
        }
    }
    let get = |key| match input.get(key) {
        Some(JsonValue::String(value)) => Some(*value),
        _ => None,
    };
    let submission = get("submission_id")?;
    let consent = input.get("consent");
    if !valid_uuid(submission) || consent != Some(&JsonValue::Boolean(true)) {
        return None;
    }
    if !matches!(input.get("website"), None | Some(JsonValue::String(""))) {
        return None;
    }

    let company_name = trim_ecmascript(get("company_name")?);
    let contact_name = trim_ecmascript(get("contact_name")?);
    let email = trim_ecmascript(get("email")?);
    let phone = trim_ecmascript(get("phone")?);
    let topic = trim_ecmascript(get("topic")?);
    let message = trim_ecmascript(get("message")?);
    let preferred_dates = trim_ecmascript(get("preferred_dates")?);
    let duration = trim_ecmascript(get("duration")?);
    let delivery_type = trim_ecmascript(get("delivery_type")?);
    let time_zone = trim_ecmascript(get("time_zone")?);
    let locale = trim_ecmascript(get("locale")?);
    let privacy_notice_version = trim_ecmascript(get("privacy_notice_version")?);

    if !bounded_nonempty(company_name, 200)
        || !bounded_nonempty(contact_name, 120)
        || utf16_len(email) > 254
        || !valid_email(email)
        || utf16_len(phone) > 60
        || phone.chars().any(|c| (c <= '\u{001f}') || c == '\u{007f}')
        || !bounded_nonempty(topic, 200)
        || !bounded_nonempty(message, 12_000)
        || utf16_len(preferred_dates) > 1_000
        || utf16_len(duration) > 200
        || !matches!(delivery_type, "online" | "onsite" | "flexible")
        || !matches!(locale, "de" | "en")
        || !bounded_nonempty(privacy_notice_version, 120)
        || !accepts_time_zone(time_zone)
    {
        return None;
    }

    let normalized_email = if email.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(email.to_ascii_lowercase())
    } else {
        Cow::Borrowed(email)
    };
    Some(Validated {
        submission,
        payload: Payload {
            company_name,
            contact_name,
            email: normalized_email,
            phone,
            topic,
            message,
            preferred_dates,
            duration,
            delivery_type,
            time_zone,
            locale,
            privacy_notice_version,
            consent: true,
        },
    })
}

fn bounded_nonempty(value: &str, max: usize) -> bool {
    !value.is_empty() && utf16_len(value) <= max
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// ECMAScript String.prototype.trim whitespace set (WhiteSpace + LineTerminator).
fn trim_ecmascript(value: &str) -> &str {
    fn whitespace(c: char) -> bool {
        matches!(c, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}'
            | '\u{2000}'..='\u{200a}' | '\u{2028}'..='\u{2029}' | '\u{202f}'
            | '\u{205f}' | '\u{3000}' | '\u{feff}')
    }
    let start = value
        .char_indices()
        .find(|(_, c)| !whitespace(*c))
        .map_or(value.len(), |(i, _)| i);
    let end = value
        .char_indices()
        .rev()
        .find(|(_, c)| !whitespace(*c))
        .map_or(start, |(i, c)| i + c.len_utf8());
    &value[start..end]
}

fn valid_uuid(value: &str) -> bool {
    let b = value.as_bytes();
    b.len() == 36
        && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
        && b.iter()
            .enumerate()
            .all(|(i, c)| [8, 13, 18, 23].contains(&i) || c.is_ascii_hexdigit())
        && matches!(b[14], b'1'..=b'8')
        && matches!(b[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
}

fn valid_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if domain.contains('@') || local.is_empty() {
        return false;
    }
    let allowed = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'\'' | b'-');
    let mut labels = local.split('.').peekable();
    while let Some(label) = labels.next() {
        if label.is_empty() {
            return false;
        }
        let bytes = label.as_bytes();
        if !bytes.iter().all(|b| allowed(*b))
            || (labels.peek().is_none()
                && !bytes
                    .last()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'+' | b'-')))
            || (local.split('.').next() != Some(label) && !allowed(bytes[0]))
        {
            return false;
        }
    }
    let Some((domain_labels, tld_text)) = domain.rsplit_once('.') else {
        return false;
    };
    let tld = tld_text.as_bytes();
    if tld.len() < 2 || !tld.iter().all(u8::is_ascii_alphabetic) {
        return false;
    }
    domain_labels.split('.').all(|label| {
        let b = label.as_bytes();
        !b.is_empty()
            && b[0].is_ascii_alphanumeric()
            && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input<'a>() -> Object<'a> {
        let mut m = Object::new();
        for (k, v) in [
            ("submission_id", "11111111-1111-4111-8111-111111111111"),
            ("company_name", " Fictional Academy \u{00a0}"),
            ("contact_name", "Fictional Contact"),
            ("email", "CAPITAL@EXAMPLE.INVALID"),
            ("phone", ""),
            ("topic", "Fictional training"),
            ("message", "Fictional request"),
            ("preferred_dates", ""),
            ("duration", "2 days"),
            ("delivery_type", "online"),
            ("time_zone", "Europe/Berlin"),
            ("locale", "en"),
            ("privacy_notice_version", "fictional-v1"),
        ] {
            m.insert(k, JsonValue::String(v));
        }
        m.insert("consent", JsonValue::Boolean(true));
        m.insert("website", JsonValue::String(""));
        m
    }

    #[test]
    fn accepts_allowlisted_input_and_preserves_trimmed_borrowed_payload() {
        let value = input();
        let result = validated_input(&value, |zone| zone == "Europe/Berlin").unwrap();
        assert_eq!(result.submission, "11111111-1111-4111-8111-111111111111");
        assert_eq!(result.payload.company_name, "Fictional Academy");
        assert_eq!(result.payload.email.as_ref(), "capital@example.invalid");
        assert!(result.payload.consent);
    }

    #[test]
    fn rejects_unknowns_wrong_types_honeypot_consent_and_runtime_zone() {
        for (key, value) in [
            ("role", JsonValue::String("admin")),
            ("consent", JsonValue::Boolean(false)),
            ("website", JsonValue::String("bot")),
            ("message", JsonValue::Other),
            ("time_zone", JsonValue::String("Bad/Zone")),
        ] {
            let mut object = input();
            object.insert(key, value);
            assert!(
                validated_input(&object, |zone| zone != "Bad/Zone").is_none(),
                "{key}"
            );
        }
    }

    #[test]
    fn matches_ecmascript_whitespace_and_utf16_length_boundaries() {
        assert_eq!(trim_ecmascript("\u{feff}\u{2003}x\u{00a0}"), "x");
        assert_eq!(utf16_len(&"😀".repeat(101)), 202);
        let mut object = input();
        let too_long = "😀".repeat(101);
        object.insert("company_name", JsonValue::String(&too_long));
        assert!(validated_input(&object, |_| true).is_none());
    }

    #[test]
    fn email_uuid_and_phone_rules_match_handler_constraints() {
        for email in [
            "first.last+training@example.invalid",
            "o'brien@example.invalid",
            "member_name-2@example.invalid",
            "a'.b@example.invalid",
            "person@sub-.example.invalid",
        ] {
            let mut object = input();
            object.insert("email", JsonValue::String(email));
            assert!(validated_input(&object, |_| true).is_some());
        }
        for email in [
            "first..last@example.invalid",
            ".first@example.invalid",
            "bad\"@example.invalid",
            "a'@example.invalid",
        ] {
            let mut object = input();
            object.insert("email", JsonValue::String(email));
            assert!(validated_input(&object, |_| true).is_none());
        }
        let mut object = input();
        object.insert(
            "submission_id",
            JsonValue::String("00000000-0000-0000-0000-000000000000"),
        );
        assert!(validated_input(&object, |_| true).is_none());
        for uuid in [
            "11111111-1111-4111-c111-111111111111",
            "11111111-1111-4111-f111-111111111111",
        ] {
            let mut object = input();
            object.insert("submission_id", JsonValue::String(uuid));
            assert!(validated_input(&object, |_| true).is_none());
        }
        let mut object = input();
        object.insert("phone", JsonValue::String("x\n9"));
        assert!(validated_input(&object, |_| true).is_none());
    }
}
