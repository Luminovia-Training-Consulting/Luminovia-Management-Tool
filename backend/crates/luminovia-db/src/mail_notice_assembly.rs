//! Pure validation and composition from a prepared notification to MIME bytes.
//!
//! This module performs no queue operations, configuration reads, or delivery.

use serde_json::{Map, Value};

use crate::mail_notice_copy::{
    Language, assignment_change, customer_order_receipt, notice_intro, notice_subject,
};
use crate::mail_notice_message::{NoticeMessage, encode};
use crate::mail_notice_offer::{CourseOffer, OfferPeriod, OfferQuote, with_schedule_and_brand};
use luminovia_domain::identifiers::is_uuid_lower;

const MAX_PREPARED_JSON_BYTES: usize = 65_536;
const MAX_ORIGIN_BYTES: usize = 2048;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Edition {
    Academy,
    Standard,
}

/// Trusted lease credentials passed separately from the prepared JSON.
/// This type intentionally does not implement Debug.
#[derive(Clone, Copy)]
pub struct TrustedLease<'a> {
    pub id: &'a str,
    pub token: &'a str,
}

/// A checked portal URL and its hostname, derived together to avoid mismatch.
/// This type intentionally does not implement Debug.
pub struct PortalOrigin {
    origin: String,
    hostname: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssemblyError {
    InvalidLease,
    InvalidOrigin,
    InvalidPrepared,
    InvalidSender,
    InvalidMessage,
}

impl PortalOrigin {
    /// Validate the worker's origin-only URL policy and derive its hostname.
    pub fn parse(input: &str) -> Result<Self, AssemblyError> {
        if input.is_empty()
            || input.len() > MAX_ORIGIN_BYTES
            || input.bytes().any(|b| b <= 0x20 || b == 0x7f || b == b'\\')
            || input.contains(['?', '#', '@'])
        {
            return Err(AssemblyError::InvalidOrigin);
        }
        let Some((scheme, remainder)) = input.split_once("://") else {
            return Err(AssemblyError::InvalidOrigin);
        };
        let scheme = scheme.to_ascii_lowercase();
        if scheme != "https" && scheme != "http" {
            return Err(AssemblyError::InvalidOrigin);
        }
        let authority_end = remainder.find('/').unwrap_or(remainder.len());
        let authority = &remainder[..authority_end];
        let path = &remainder[authority_end..];
        if authority.is_empty() || !(path.is_empty() || path.bytes().all(|b| b == b'/')) {
            return Err(AssemblyError::InvalidOrigin);
        }

        let (hostname, port) = parse_authority(authority)?;
        let ip = hostname.parse::<std::net::IpAddr>().ok();
        if scheme == "http" && !ip.is_some_and(|address| address.is_loopback()) {
            return Err(AssemblyError::InvalidOrigin);
        }
        if !valid_origin_hostname(&hostname) {
            return Err(AssemblyError::InvalidOrigin);
        }
        if let Some(port) = port {
            let Ok(port) = port.parse::<u16>() else {
                return Err(AssemblyError::InvalidOrigin);
            };
            if port == 0 {
                return Err(AssemblyError::InvalidOrigin);
            }
        }
        Ok(Self {
            origin: input.trim_end_matches('/').to_owned(),
            hostname,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.origin
    }

    pub fn hostname(&self) -> &str {
        &self.hostname
    }
}

fn parse_authority(authority: &str) -> Result<(String, Option<&str>), AssemblyError> {
    if let Some(bracketed) = authority.strip_prefix('[') {
        let Some(close) = bracketed.find(']') else {
            return Err(AssemblyError::InvalidOrigin);
        };
        let host = &bracketed[..close];
        if host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(AssemblyError::InvalidOrigin);
        }
        let rest = &bracketed[close + 1..];
        let port = if rest.is_empty() {
            None
        } else if let Some(port) = rest.strip_prefix(':') {
            Some(port)
        } else {
            return Err(AssemblyError::InvalidOrigin);
        };
        return Ok((host.to_ascii_lowercase(), port));
    }
    if authority.matches(':').count() > 1 {
        return Err(AssemblyError::InvalidOrigin);
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty() || port.is_some_and(str::is_empty) {
        return Err(AssemblyError::InvalidOrigin);
    }
    Ok((host.to_ascii_lowercase(), port))
}

fn valid_origin_hostname(host: &str) -> bool {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

/// Sanitize a dynamic platform brand name for MIME `From:` headers (ASCII letters,
/// digits, spaces, hyphens only), falling back to `"Luminovia"`.
fn from_display_name(brand: &str) -> String {
    let mut mapped = String::with_capacity(brand.len());
    for ch in brand.chars() {
        match ch {
            'ä' => mapped.push_str("ae"),
            'ö' => mapped.push_str("oe"),
            'ü' => mapped.push_str("ue"),
            'ß' => mapped.push_str("ss"),
            'Ä' => mapped.push_str("Ae"),
            'Ö' => mapped.push_str("Oe"),
            'Ü' => mapped.push_str("Ue"),
            c if c.is_ascii_alphanumeric() || c == ' ' || c == '-' => mapped.push(c),
            _ => mapped.push(' '),
        }
    }
    let collapsed = mapped.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = String::new();
    for ch in collapsed.chars() {
        if out.len() + ch.len_utf8() > 72 {
            break;
        }
        out.push(ch);
    }
    let trimmed = out.trim();
    if trimmed.is_empty() {
        "Luminovia".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Validate the prepared JSON against the legacy worker contract, compose the
/// selected notice, and return bounded MIME bytes ready for SMTP DATA.
pub fn assemble(
    prepared_json: &str,
    lease: TrustedLease<'_>,
    edition: Edition,
    portal: &PortalOrigin,
    smtp_username: &str,
    date: &str,
) -> Result<Vec<u8>, AssemblyError> {
    if !is_uuid_lower(lease.id) || !is_uuid_lower(lease.token) {
        return Err(AssemblyError::InvalidLease);
    }
    if prepared_json.len() > MAX_PREPARED_JSON_BYTES {
        return Err(AssemblyError::InvalidPrepared);
    }
    let prepared: Value =
        serde_json::from_str(prepared_json).map_err(|_| AssemblyError::InvalidPrepared)?;
    let prepared = validate_prepared(&prepared, lease)?;
    if !valid_email(smtp_username) {
        return Err(AssemblyError::InvalidSender);
    }

    let academy = edition == Edition::Academy;
    let language = if prepared.locale == "de" {
        Language::German
    } else {
        Language::English
    };
    let brand = if academy {
        "Luminovia"
    } else {
        prepared
            .brand_name
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("Luminovia")
    };
    let (subject, body) = compose(&prepared, language, academy, brand, portal)?;
    let from = format!("{} <{smtp_username}>", from_display_name(brand));
    let message_id = if academy {
        format!("<academy-notification.{}@{}>", lease.id, portal.hostname())
    } else {
        prepared.message_id.to_owned()
    };
    let lease_header = academy.then(|| format!("{} {}", lease.id, lease.token));
    encode(NoticeMessage {
        from: &from,
        to: prepared.recipient,
        subject: &subject,
        date,
        message_id: &message_id,
        body: &body,
        academy_lease: lease_header.as_deref(),
    })
    .map_err(|_| AssemblyError::InvalidMessage)
}

struct CourseStartLecturer<'a> {
    id: &'a str,
    display_name: &'a str,
}

struct CourseStart<'a> {
    run_id: &'a str,
    starts_at: &'a str,
    time_zone: &'a str,
    code: Option<&'a str>,
    lecturers: Vec<CourseStartLecturer<'a>>,
}

struct ValidatedPrepared<'a> {
    recipient: &'a str,
    locale: &'a str,
    kind: &'a str,
    message_id: &'a str,
    brand_name: Option<&'a str>,
    object: &'a Map<String, Value>,
    offer: Option<CourseOffer<'a>>,
    course_start: Option<CourseStart<'a>>,
}

fn validate_brand_label<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    max_chars: usize,
) -> Result<Option<&'a str>, AssemblyError> {
    let Some(value) = object.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let text = value
        .as_str()
        .filter(|s| {
            let count = s.chars().count();
            (1..=max_chars).contains(&count) && !s.chars().any(char::is_control)
        })
        .ok_or(AssemblyError::InvalidPrepared)?;
    Ok(Some(text))
}

fn parse_course_start(value: &Value) -> Result<CourseStart<'_>, AssemblyError> {
    let obj = value.as_object().ok_or(AssemblyError::InvalidPrepared)?;
    let run_id = string(obj, "run_id")
        .filter(|s| is_uuid_lower(s))
        .ok_or(AssemblyError::InvalidPrepared)?;
    let starts_at = string(obj, "starts_at")
        .filter(|s| s.parse::<jiff::Timestamp>().is_ok())
        .ok_or(AssemblyError::InvalidPrepared)?;
    let time_zone = string(obj, "time_zone")
        .filter(|s| jiff::tz::TimeZone::get(s).is_ok())
        .ok_or(AssemblyError::InvalidPrepared)?;
    let code = match obj.get("code") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_str()
                .filter(|s| {
                    let count = s.chars().count();
                    (1..=64).contains(&count) && !s.chars().any(char::is_control)
                })
                .ok_or(AssemblyError::InvalidPrepared)?,
        ),
    };
    let mut lecturers = Vec::new();
    if let Some(items) = obj.get("lecturers") {
        let arr = items.as_array().ok_or(AssemblyError::InvalidPrepared)?;
        if arr.len() > 16 {
            return Err(AssemblyError::InvalidPrepared);
        }
        for item in arr {
            let entry = item.as_object().ok_or(AssemblyError::InvalidPrepared)?;
            let id = string(entry, "id")
                .filter(|s| is_uuid_lower(s))
                .ok_or(AssemblyError::InvalidPrepared)?;
            let display_name = string(entry, "display_name")
                .filter(|s| {
                    let count = s.chars().count();
                    (1..=120).contains(&count) && !s.chars().any(char::is_control)
                })
                .ok_or(AssemblyError::InvalidPrepared)?;
            lecturers.push(CourseStartLecturer { id, display_name });
        }
    }
    Ok(CourseStart {
        run_id,
        starts_at,
        time_zone,
        code,
        lecturers,
    })
}

fn validate_prepared<'a>(
    value: &'a Value,
    lease: TrustedLease<'_>,
) -> Result<ValidatedPrepared<'a>, AssemblyError> {
    let Some(object) = value.as_object() else {
        return Err(AssemblyError::InvalidPrepared);
    };
    if string(object, "id") != Some(lease.id) || string(object, "lease_token") != Some(lease.token)
    {
        return Err(AssemblyError::InvalidPrepared);
    }
    let Some(recipient) = string(object, "recipient").filter(|s| valid_email(s)) else {
        return Err(AssemblyError::InvalidPrepared);
    };
    let Some(locale) = string(object, "locale").filter(|s| *s == "de" || *s == "en") else {
        return Err(AssemblyError::InvalidPrepared);
    };
    let Some(kind) = string(object, "kind") else {
        return Err(AssemblyError::InvalidPrepared);
    };
    let Some(message_id) = string(object, "message_id") else {
        return Err(AssemblyError::InvalidPrepared);
    };
    let expected_id = format!("<luminovia-notification.{}@luminovia.org>", lease.id);
    if message_id != expected_id {
        return Err(AssemblyError::InvalidPrepared);
    }

    let brand_name = validate_brand_label(object, "brand_name", 72)?;
    let _brand_short_name = validate_brand_label(object, "brand_short_name", 20)?;

    let offer = if kind == "course_offer_published" {
        Some(parse_course_offer(
            object.get("offer").ok_or(AssemblyError::InvalidPrepared)?,
        )?)
    } else {
        None
    };
    let course_start = if let Some(raw) = object.get("course_start") {
        if !matches!(
            kind,
            "course_start_lecturer_reminder" | "course_start_company_reminder"
        ) {
            return Err(AssemblyError::InvalidPrepared);
        }
        Some(parse_course_start(raw)?)
    } else {
        None
    };
    if object.contains_key("course_heading")
        && !string(object, "course_heading").is_some_and(|s| s.chars().count() <= 200)
    {
        return Err(AssemblyError::InvalidPrepared);
    }
    if object.contains_key("course_job_id")
        && !string(object, "course_job_id").is_some_and(is_uuid_lower)
    {
        return Err(AssemblyError::InvalidPrepared);
    }
    if let Some(change) = object.get("assignment_change") {
        if kind != "assignment_change" {
            return Err(AssemblyError::InvalidPrepared);
        }
        let Some(change) = change.as_object() else {
            return Err(AssemblyError::InvalidPrepared);
        };
        if !string(change, "id").is_some_and(is_uuid_lower)
            || !string(change, "state")
                .is_some_and(|state| assignment_change(state, Language::English).is_some())
        {
            return Err(AssemblyError::InvalidPrepared);
        }
    }
    if object.contains_key("customer_order_request_id")
        && (customer_order_receipt(kind, Language::English).is_none()
            || !string(object, "customer_order_request_id").is_some_and(is_uuid_lower))
    {
        return Err(AssemblyError::InvalidPrepared);
    }

    Ok(ValidatedPrepared {
        recipient,
        locale,
        kind,
        message_id,
        brand_name,
        object,
        offer,
        course_start,
    })
}

fn string<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    object.get(key).and_then(Value::as_str)
}

fn parse_cents(value: &str) -> Option<u64> {
    let (whole, fractional) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || whole.len() > 14
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || fractional.len() > 2
        || (value.contains('.') && fractional.is_empty())
        || !fractional.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let units = whole.parse::<u64>().ok()?;
    let fraction = match fractional.len() {
        0 => 0,
        1 => fractional.parse::<u64>().ok()? * 10,
        _ => fractional.parse::<u64>().ok()?,
    };
    units.checked_mul(100)?.checked_add(fraction)
}

fn valid_email(value: &str) -> bool {
    if value.len() > 254 || value.contains("..") {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || !local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_{|}~-".contains(&b) || b == 0x60)
    {
        return false;
    }
    let Some((host, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    !host.is_empty()
        && host
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .as_bytes()
            .last()
            .is_some_and(u8::is_ascii_alphanumeric)
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        && (2..=63).contains(&tld.len())
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
}

fn format_course_start_details(
    cs: &CourseStart<'_>,
    kind: &str,
    language: Language,
    portal: &PortalOrigin,
) -> Result<String, AssemblyError> {
    use jiff::{Timestamp, tz::TimeZone};
    use std::fmt::Write;
    let german = language == Language::German;
    let instant = cs
        .starts_at
        .parse::<Timestamp>()
        .map_err(|_| AssemblyError::InvalidPrepared)?;
    let zone = TimeZone::get(cs.time_zone).map_err(|_| AssemblyError::InvalidPrepared)?;
    let local = zone.to_datetime(instant);
    let formatted = local.strftime(if german {
        "%d.%m.%Y %H:%M"
    } else {
        "%Y-%m-%d %H:%M"
    });
    let mut lines = Vec::new();
    if let Some(code) = cs.code {
        let code = normalize_python_whitespace(code);
        if !code.is_empty() {
            lines.push(if german {
                format!("Kursnummer: {code}")
            } else {
                format!("Course code: {code}")
            });
        }
    }
    lines.push(if german {
        format!("Kursstart: {formatted} ({})", cs.time_zone)
    } else {
        format!("Course start: {formatted} ({})", cs.time_zone)
    });
    if kind == "course_start_company_reminder" && !cs.lecturers.is_empty() {
        let mut block = if german {
            "Zugewiesene Dozierende:".to_owned()
        } else {
            "Assigned lecturers:".to_owned()
        };
        let origin = portal.as_str();
        for lecturer in &cs.lecturers {
            let name = normalize_python_whitespace(lecturer.display_name);
            let label = if german {
                "Profil & Lebenslauf (CV)"
            } else {
                "Profile & CV"
            };
            let _ = write!(
                &mut block,
                "\n• {name} – {label}: {origin}/people/{}",
                lecturer.id
            );
        }
        lines.push(block);
    }
    Ok(lines.join("\n"))
}

fn compose(
    prepared: &ValidatedPrepared<'_>,
    language: Language,
    academy: bool,
    brand: &str,
    portal: &PortalOrigin,
) -> Result<(String, String), AssemblyError> {
    if !academy && let Some((subject, body)) = customer_order_receipt(prepared.kind, language) {
        return Ok((
            format!("{brand}: {subject}"),
            format!("{body}\n\n{}/courses\n", portal.as_str()),
        ));
    }

    if !academy && prepared.kind == "course_offer_published" {
        let offer = prepared
            .offer
            .as_ref()
            .ok_or(AssemblyError::InvalidPrepared)?;
        let schedule = course_schedule(&prepared.object["offer"], offer, language)?;
        let (subject, body) =
            with_schedule_and_brand(offer, portal.as_str(), language, &schedule, Some(brand));
        return Ok((subject, body));
    }

    let mut subject = notice_subject(prepared.kind, language, academy).to_owned();
    let mut intro = notice_intro(prepared.kind, language, academy);
    let mut path = match string(prepared.object, "course_job_id") {
        Some(job) if !academy => format!("/jobs/{job}"),
        _ => "/notifications".to_owned(),
    };
    let mut details = String::new();
    if !academy
        && prepared.kind == "assignment_change"
        && let Some(change) = prepared
            .object
            .get("assignment_change")
            .and_then(Value::as_object)
    {
        let state = string(change, "state").ok_or(AssemblyError::InvalidPrepared)?;
        let (localized_subject, localized_intro) =
            assignment_change(state, language).ok_or(AssemblyError::InvalidPrepared)?;
        subject = localized_subject.to_owned();
        intro = localized_intro;
        let id = string(change, "id").ok_or(AssemblyError::InvalidPrepared)?;
        path = format!("/changes/{id}");
    }
    if !academy && let Some(cs) = &prepared.course_start {
        path = if prepared.kind == "course_start_lecturer_reminder" {
            format!("/readiness/{}", cs.run_id)
        } else {
            format!("/courses?run={}", cs.run_id)
        };
        details = format_course_start_details(cs, prepared.kind, language, portal)?;
    }
    if !academy {
        subject.insert_str(0, ": ");
        subject.insert_str(0, brand);
    }
    let heading = string(prepared.object, "course_heading").unwrap_or("");
    let heading = normalize_python_whitespace(heading);
    if !heading.is_empty() {
        subject.push_str(" – ");
        subject.push_str(&heading);
    }
    let link = format!("{}{path}", portal.as_str());
    let closing = match language {
        Language::German => {
            "Melde dich an, um die Meldung sicher zu öffnen. Deine E-Mail-Einstellungen kannst du im Portal ändern."
        }
        Language::English => {
            "Sign in to open the update securely. You can change your email preferences in the portal."
        }
    };
    let body = [
        intro,
        heading.as_str(),
        details.as_str(),
        link.as_str(),
        closing,
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n")
        + "\n";
    Ok((subject, body))
}

/// Older outbox payloads carry only the overall period. New ones also include
/// bounded, sorted session pairs. Never echo unparsed wire text into the mail.
fn course_schedule(
    raw: &Value,
    offer: &CourseOffer<'_>,
    language: Language,
) -> Result<String, AssemblyError> {
    use crate::mail_notice_offer::PREVIEW_LIMIT;
    use jiff::{Timestamp, tz::TimeZone};
    use std::fmt::Write;
    let invalid = || AssemblyError::InvalidPrepared;
    if raw.get("sessions").is_none() && raw.get("session_count").is_none() {
        return Ok(String::new());
    }
    let count = raw["session_count"]
        .as_u64()
        .filter(|n| (1..=50_000).contains(n))
        .ok_or_else(invalid)? as usize;
    let pairs = raw["sessions"]
        .as_array()
        .filter(|v| v.len() == count.min(PREVIEW_LIMIT))
        .ok_or_else(invalid)?;
    let period = offer.period.ok_or_else(invalid)?;
    let zone = TimeZone::get(period.time_zone).map_err(|_| invalid())?;
    let first = period
        .starts_at
        .parse::<Timestamp>()
        .map_err(|_| invalid())?;
    let last = period.ends_at.parse::<Timestamp>().map_err(|_| invalid())?;
    let german = language == Language::German;
    let mut result = if german {
        format!("Termine ({count})")
    } else {
        format!("Sessions ({count})")
    };
    let mut previous = first;
    let mut latest = first;
    for (index, pair) in pairs.iter().enumerate() {
        let pair = pair
            .as_array()
            .filter(|p| p.len() == 2)
            .ok_or_else(invalid)?;
        let instant = |v: &Value| {
            v.as_str()
                .and_then(|s| s.parse::<Timestamp>().ok())
                .ok_or_else(invalid)
        };
        let start = instant(&pair[0])?;
        let end = instant(&pair[1])?;
        if (index == 0 && start != first) || start < previous || start >= end || end > last {
            return Err(invalid());
        }
        previous = start;
        latest = latest.max(end);
        let a = zone.to_datetime(start);
        let b = zone.to_datetime(end);
        let pattern = if german {
            "%d.%m.%Y %H:%M"
        } else {
            "%Y-%m-%d %H:%M"
        };
        let end_pattern = if a.date() == b.date() {
            "%H:%M"
        } else {
            pattern
        };
        // Writing into `String` is infallible.
        let _ = write!(
            &mut result,
            "\n• {} – {}",
            a.strftime(pattern),
            b.strftime(end_pattern)
        );
    }
    if count > pairs.len() {
        let remaining = count - pairs.len();
        if german {
            let _ = write!(&mut result, "\nWeitere Termine im Portal ({remaining})");
        } else {
            let _ = write!(&mut result, "\nMore sessions in the portal ({remaining})");
        }
    } else if latest != last {
        return Err(invalid());
    }
    if count == 1 {
        result.clear();
    }
    Ok(result)
}

fn parse_course_offer(value: &Value) -> Result<CourseOffer<'_>, AssemblyError> {
    let offer = value.as_object().ok_or(AssemblyError::InvalidPrepared)?;
    let id = string(offer, "id").ok_or(AssemblyError::InvalidPrepared)?;
    if !is_uuid_lower(id) {
        return Err(AssemblyError::InvalidPrepared);
    }
    let title = string(offer, "title").ok_or(AssemblyError::InvalidPrepared)?;
    let description = string(offer, "description").ok_or(AssemblyError::InvalidPrepared)?;
    if !(1..=200).contains(&title.chars().count()) || description.chars().count() > 12_000 {
        return Err(AssemblyError::InvalidPrepared);
    }
    let internal = offer
        .get("internal")
        .and_then(Value::as_bool)
        .ok_or(AssemblyError::InvalidPrepared)?;
    let quote = match offer.get("quote") {
        Some(Value::Null) => None,
        Some(Value::Object(quote)) => {
            let currency = string(quote, "currency").ok_or(AssemblyError::InvalidPrepared)?;
            if !matches!(currency, "EUR" | "AUD" | "USD" | "CHF") {
                return Err(AssemblyError::InvalidPrepared);
            }
            Some(OfferQuote {
                total_amount_cents: parse_cents(
                    string(quote, "total_amount").ok_or(AssemblyError::InvalidPrepared)?,
                )
                .ok_or(AssemblyError::InvalidPrepared)?,
                currency,
            })
        }
        _ => return Err(AssemblyError::InvalidPrepared),
    };
    let period = offer
        .get("period")
        .and_then(Value::as_object)
        .and_then(|dates| {
            Some(OfferPeriod {
                starts_at: string(dates, "starts_at")?,
                ends_at: string(dates, "ends_at")?,
                time_zone: string(dates, "time_zone")?,
            })
        });
    Ok(CourseOffer {
        id,
        title,
        description,
        internal,
        quote,
        period,
    })
}

fn python_whitespace(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\u{001c}'..='\u{001f}')
}

fn normalize_python_whitespace(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut pending = false;
    for ch in value.chars() {
        if python_whitespace(ch) {
            pending = !output.is_empty();
        } else {
            if pending {
                output.push(' ');
                pending = false;
            }
            output.push(ch);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde_json::json;

    const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";
    const TOKEN: &str = "11234567-89ab-cdef-0123-456789abcdef";
    const JOB: &str = "21234567-89ab-cdef-0123-456789abcdef";
    const CHANGE: &str = "31234567-89ab-cdef-0123-456789abcdef";
    const DATE: &str = "Mon, 14 Dec 2026 10:00:00 GMT";

    fn portal() -> PortalOrigin {
        PortalOrigin::parse("https://Portal.Example/").unwrap()
    }

    fn prepared(kind: &str) -> Value {
        json!({
            "id": ID,
            "lease_token": TOKEN,
            "recipient": "person@example.test",
            "locale": "en",
            "kind": kind,
            "message_id": format!("<luminovia-notification.{ID}@luminovia.org>")
        })
    }

    fn assemble_value(value: &Value, edition: Edition) -> Result<Vec<u8>, AssemblyError> {
        assemble(
            &value.to_string(),
            TrustedLease {
                id: ID,
                token: TOKEN,
            },
            edition,
            &portal(),
            "sender@example.test",
            DATE,
        )
    }

    fn decoded_subject(message: &[u8]) -> String {
        let marker = b"Subject: ";
        let start = message
            .windows(marker.len())
            .position(|w| w == marker)
            .unwrap()
            + marker.len();
        let end = message[start..]
            .windows(8)
            .position(|w| w == b"\r\nDate: ")
            .unwrap()
            + start;
        let unfolded = String::from_utf8_lossy(&message[start..end]).replace("\r\n ", " ");
        let mut bytes = Vec::new();
        for word in unfolded.split(' ') {
            let payload = word
                .strip_prefix("=?UTF-8?B?")
                .unwrap()
                .strip_suffix("?=")
                .unwrap();
            bytes.extend_from_slice(&STANDARD.decode(payload).unwrap());
        }
        String::from_utf8(bytes).unwrap()
    }

    fn decoded_body(message: &[u8]) -> String {
        let start = message.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let encoded = message[start..]
            .split(|b| *b == b'\n')
            .flat_map(|line| line.iter().copied().filter(|b| *b != b'\r'))
            .collect::<Vec<_>>();
        String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap()
    }

    #[test]
    fn portal_origin_derives_hostname_and_matches_legacy_trim_policy() {
        let origin = PortalOrigin::parse("HTTPS://Portal.Example:443////").unwrap();
        assert_eq!(origin.as_str(), "HTTPS://Portal.Example:443");
        assert_eq!(origin.hostname(), "portal.example");
        assert_eq!(
            PortalOrigin::parse("http://127.0.0.2:8080/")
                .unwrap()
                .hostname(),
            "127.0.0.2"
        );
        assert_eq!(
            PortalOrigin::parse("http://[::1]:8080/")
                .unwrap()
                .hostname(),
            "::1"
        );
    }

    #[test]
    fn origin_rejects_non_loopback_http_and_unsafe_components() {
        for origin in [
            "http://localhost",
            "http://example.test",
            "https://user@example.test",
            "https://example.test/path",
            "https://example.test?query",
            "https://example.test#fragment",
            "https://example.test:0",
            "https://example.test:65536",
            "https://[broken",
        ] {
            assert!(PortalOrigin::parse(origin).is_err(), "{origin}");
        }
    }

    #[test]
    fn standard_generic_notice_preserves_subject_body_and_job_link() {
        let mut value = prepared("job_matching");
        value["course_heading"] = json!("  Rust\tfor\nTeams ");
        value["course_job_id"] = json!(JOB);
        let wire = assemble_value(&value, Edition::Standard).unwrap();
        assert_eq!(
            decoded_subject(&wire),
            "Luminovia: A course assignment matches your profile – Rust for Teams"
        );
        assert_eq!(
            decoded_body(&wire),
            "A course assignment matches your profile\r\n\r\nRust for Teams\r\n\r\nhttps://Portal.Example/jobs/21234567-89ab-cdef-0123-456789abcdef\r\n\r\nSign in to open the update securely. You can change your email preferences in the portal.\r\n"
        );
        let expected_id = format!("Message-ID: <luminovia-notification.{ID}@luminovia.org>");
        assert!(
            wire.windows(expected_id.len())
                .any(|w| w == expected_id.as_bytes())
        );
    }

    #[test]
    fn assignment_and_receipt_special_paths_take_precedence() {
        let mut change = prepared("assignment_change");
        change["assignment_change"] = json!({"id": CHANGE, "state": "accepted"});
        change["course_heading"] = json!(" Heading ");
        let wire = assemble_value(&change, Edition::Standard).unwrap();
        assert_eq!(
            decoded_subject(&wire),
            "Luminovia: Assignment change accepted – Heading"
        );
        assert!(decoded_body(&wire).contains(&format!("https://Portal.Example/changes/{CHANGE}")));

        let mut receipt = prepared("customer_order_submitted");
        receipt["customer_order_request_id"] = json!(JOB);
        receipt["course_heading"] = json!("ignored");
        let wire = assemble_value(&receipt, Edition::Standard).unwrap();
        assert_eq!(
            decoded_subject(&wire),
            "Luminovia: We received your course order"
        );
        assert_eq!(
            decoded_body(&wire),
            "Your course order has been submitted. You can check its status in the company portal.\r\n\r\nhttps://Portal.Example/courses\r\n"
        );
    }

    #[test]
    fn published_course_includes_code_fee_local_schedule_and_link() {
        let mut v = prepared("course_offer_published");
        v["locale"] = json!("de");
        v["offer"] = json!({
            "id":JOB,"title":"MASL2 – Machine Learning","description":"Lernziele und Inhalte",
            "internal":false,"quote":{"currency":"EUR","total_amount":"2000.00"},
            "period":{"starts_at":"2027-03-26T07:00:00Z","ends_at":"2027-03-29T11:00:00Z","time_zone":"Europe/Berlin"},
            "sessions":[["2027-03-26T07:00:00Z","2027-03-26T12:00:00Z"],["2027-03-29T06:00:00Z","2027-03-29T11:00:00Z"]],
            "session_count":2
        });
        let mail = assemble_value(&v, Edition::Standard).unwrap();
        let body = decoded_body(&mail);
        assert!(decoded_subject(&mail).contains("MASL2 – Machine Learning"));
        for part in [
            "Kurskürzel: MASL2",
            "26.03.2027 08:00 – 13:00",
            "29.03.2027 08:00 – 13:00",
            "Lernziele und Inhalte",
            "2.000,00 EUR",
            &format!("/jobs/{JOB}"),
        ] {
            assert!(body.contains(part), "{part}");
        }
        v["offer"]["internal"] = json!(true);
        assert!(
            !decoded_body(&assemble_value(&v, Edition::Standard).unwrap()).contains("2.000,00")
        );
        v["offer"]["sessions"][0][1] = json!("invalid");
        assert!(assemble_value(&v, Edition::Standard).is_err());
    }

    #[test]
    fn standard_offer_preserves_decimal_currency_and_localized_link() {
        let mut value = prepared("course_offer_published");
        value["offer"] = json!({
            "id": JOB,
            "title": "Advanced Rust",
            "description": "Build safe systems.",
            "internal": false,
            "quote": {"currency": "EUR", "total_amount": "1234.5"}
        });
        let wire = assemble_value(&value, Edition::Standard).unwrap();
        assert_eq!(
            decoded_subject(&wire),
            "Luminovia: New course assignment – Advanced Rust"
        );
        assert!(decoded_body(&wire).contains("Your fee for the entire assignment: 1,234.50 EUR"));
        assert!(decoded_body(&wire).contains(&format!("https://Portal.Example/jobs/{JOB}")));
    }

    #[test]
    fn offer_id_must_be_canonical_uuid_in_both_editions() {
        for edition in [Edition::Standard, Edition::Academy] {
            let make_offer = |id: &str| {
                let mut value = prepared("course_offer_published");
                value["offer"] = json!({
                    "id": id,
                    "title": "Course",
                    "description": "Details",
                    "internal": false,
                    "quote": null
                });
                value
            };
            assert!(assemble_value(&make_offer(JOB), edition).is_ok());
            assert_eq!(
                assemble_value(&make_offer("not-a-uuid"), edition),
                Err(AssemblyError::InvalidPrepared)
            );
            assert_eq!(
                assemble_value(&make_offer(&JOB.to_ascii_uppercase()), edition),
                Err(AssemblyError::InvalidPrepared)
            );
        }
    }

    #[test]
    fn offer_schedule_uses_c018_rfc3339_and_zone_formatting() {
        let mut value = prepared("course_offer_published");
        value["offer"] = json!({
            "id": JOB,
            "title": "Advanced Rust",
            "description": "Build safe systems.",
            "internal": false,
            "quote": null,
            "period": {
                "starts_at": "2026-03-29T00:55:00Z",
                "ends_at": "2026-03-29T01:05:00Z",
                "time_zone": "Europe/Berlin"
            }
        });
        let wire = assemble_value(&value, Edition::Standard).unwrap();
        assert!(
            decoded_body(&wire)
                .contains("Course period: 2026-03-29 01:55 – 2026-03-29 03:05 (Europe/Berlin)")
        );
    }

    #[test]
    fn period_forms_beyond_c018_rfc3339_parser_are_omitted() {
        // Python datetime.fromisoformat accepts this underscore separator, but the
        // established C-018 Timestamp parser expects RFC3339 and omits it.
        let mut value = prepared("course_offer_published");
        value["offer"] = json!({
            "id": JOB,
            "title": "Advanced Rust",
            "description": "Build safe systems.",
            "internal": false,
            "quote": null,
            "period": {
                "starts_at": "2026-03-29_00:55:00+00:00",
                "ends_at": "2026-03-29_01:05:00+00:00",
                "time_zone": "Europe/Berlin"
            }
        });
        let wire = assemble_value(&value, Edition::Standard).unwrap();
        assert!(!decoded_body(&wire).contains("Course period:"));
    }

    #[test]
    fn academy_uses_synthetic_id_lease_and_generic_notification_route() {
        let mut value = prepared("assignment_change");
        value["assignment_change"] = json!({"id": CHANGE, "state": "accepted"});
        value["course_job_id"] = json!(JOB);
        let wire = assemble_value(&value, Edition::Academy).unwrap();
        assert_eq!(decoded_subject(&wire), "Update to your assignment");
        let expected_id = format!("Message-ID: <academy-notification.{ID}@portal.example>");
        assert!(
            wire.windows(expected_id.len())
                .any(|w| w == expected_id.as_bytes())
        );
        let lease_name = b"X-Luminovia-Notification-Lease: ";
        assert!(wire.windows(lease_name.len()).any(|w| w == lease_name));
        assert!(decoded_body(&wire).contains("https://Portal.Example/notifications"));
        assert!(!decoded_body(&wire).contains("/changes/"));
    }

    #[test]
    fn prepared_validation_preserves_absent_versus_null_optional_fields() {
        for (key, value) in [
            ("course_heading", Value::Null),
            ("course_job_id", Value::Null),
            ("assignment_change", Value::Null),
            ("customer_order_request_id", Value::Null),
        ] {
            let mut payload = prepared("job_matching");
            payload[key] = value;
            assert_eq!(
                assemble_value(&payload, Edition::Standard),
                Err(AssemblyError::InvalidPrepared)
            );
        }
    }

    #[test]
    fn prepared_validation_checks_lease_locale_email_offer_and_limits() {
        let mut payload = prepared("job_matching");
        payload["lease_token"] = json!("21234567-89ab-cdef-0123-456789abcdef");
        assert_eq!(
            assemble_value(&payload, Edition::Standard),
            Err(AssemblyError::InvalidPrepared)
        );

        let mut payload = prepared("job_matching");
        payload["recipient"] = json!("bad address");
        assert_eq!(
            assemble_value(&payload, Edition::Standard),
            Err(AssemblyError::InvalidPrepared)
        );

        let mut payload = prepared("job_matching");
        payload["locale"] = json!("fr");
        assert_eq!(
            assemble_value(&payload, Edition::Standard),
            Err(AssemblyError::InvalidPrepared)
        );

        let mut payload = prepared("course_offer_published");
        payload["offer"] = json!({
            "id": JOB, "title": "Course", "description": "Details",
            "internal": false, "quote": {"currency": "EUR", "total_amount": "1.001"}
        });
        assert_eq!(
            assemble_value(&payload, Edition::Standard),
            Err(AssemblyError::InvalidPrepared)
        );
    }

    #[test]
    fn rejects_invalid_lease_date_sender_and_oversized_prepared_json() {
        assert_eq!(
            assemble(
                &prepared("job_matching").to_string(),
                TrustedLease {
                    id: ID,
                    token: "bad"
                },
                Edition::Standard,
                &portal(),
                "sender@example.test",
                DATE,
            ),
            Err(AssemblyError::InvalidLease)
        );
        let mut payload = prepared("job_matching");
        assert_eq!(
            assemble(
                &payload.to_string(),
                TrustedLease {
                    id: ID,
                    token: TOKEN
                },
                Edition::Standard,
                &portal(),
                "invalid",
                DATE,
            ),
            Err(AssemblyError::InvalidSender)
        );
        assert_eq!(
            assemble(
                &payload.to_string(),
                TrustedLease {
                    id: ID,
                    token: TOKEN
                },
                Edition::Standard,
                &portal(),
                "sender@example.test",
                "tomorrow",
            ),
            Err(AssemblyError::InvalidMessage)
        );
        let huge = " ".repeat(MAX_PREPARED_JSON_BYTES + 1);
        assert_eq!(
            assemble(
                &huge,
                TrustedLease {
                    id: ID,
                    token: TOKEN
                },
                Edition::Standard,
                &portal(),
                "sender@example.test",
                DATE,
            ),
            Err(AssemblyError::InvalidPrepared)
        );
        payload["message_id"] = json!("wrong");
        assert_eq!(
            assemble_value(&payload, Edition::Standard),
            Err(AssemblyError::InvalidPrepared)
        );
    }

    #[test]
    fn custom_brand_applies_to_from_header_and_subject_with_umlaut_sanitization() {
        let mut value = prepared("job_matching");
        value["locale"] = json!("de");
        value["brand_name"] = json!("Büro Süd Training & Co.");
        let wire = assemble_value(&value, Edition::Standard).unwrap();
        let text = String::from_utf8_lossy(&wire);
        assert!(text.starts_with("From: Buero Sued Training Co <sender@example.test>\r\n"));
        assert!(decoded_subject(&wire).starts_with("Büro Süd Training & Co.: "));
    }

    #[test]
    fn course_start_reminders_render_readiness_and_company_cv_links() {
        let run = "41234567-89ab-cdef-0123-456789abcdef";
        let lecturer = "51234567-89ab-cdef-0123-456789abcdef";

        let mut lec = prepared("course_start_lecturer_reminder");
        lec["locale"] = json!("de");
        lec["course_heading"] = json!("Rust Kompakt");
        lec["course_start"] = json!({
            "run_id": run,
            "starts_at": "2026-12-22T08:00:00Z",
            "time_zone": "Europe/Berlin",
            "code": "RS-101",
            "lecturers": []
        });
        let lec_wire = assemble_value(&lec, Edition::Standard).unwrap();
        let lec_body = decoded_body(&lec_wire);
        assert!(lec_body.contains("Kursnummer: RS-101"));
        assert!(lec_body.contains("22.12.2026 09:00 (Europe/Berlin)"));
        assert!(lec_body.contains(&format!("https://Portal.Example/readiness/{run}")));

        let mut comp = prepared("course_start_company_reminder");
        comp["locale"] = json!("de");
        comp["brand_name"] = json!("Acme Akademie");
        comp["course_heading"] = json!("Rust Kompakt");
        comp["course_start"] = json!({
            "run_id": run,
            "starts_at": "2026-12-22T08:00:00Z",
            "time_zone": "Europe/Berlin",
            "code": "RS-101",
            "lecturers": [{"id": lecturer, "display_name": "Ada Lovelace"}]
        });
        let comp_wire = assemble_value(&comp, Edition::Standard).unwrap();
        assert!(
            decoded_subject(&comp_wire).starts_with("Acme Akademie: Ihr Kurs startet in 3 Tagen")
        );
        let comp_body = decoded_body(&comp_wire);
        assert!(comp_body.contains("Kursnummer: RS-101"));
        assert!(comp_body.contains(&format!(
            "• Ada Lovelace – Profil & Lebenslauf (CV): https://Portal.Example/people/{lecturer}"
        )));
        assert!(comp_body.contains(&format!("https://Portal.Example/courses?run={run}")));

        // Reject course_start on unrelated notice kind
        let mut wrong_kind = prepared("job_matching");
        wrong_kind["course_start"] = comp["course_start"].clone();
        assert_eq!(
            assemble_value(&wrong_kind, Edition::Standard),
            Err(AssemblyError::InvalidPrepared)
        );
    }
}
