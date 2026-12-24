//! Localized course-offer mail content for the native notification worker.
//!
//! This module builds only the subject and body. Callers remain responsible for
//! binding and validating wire fields, URLs, MIME encoding, and delivery.

use crate::mail_notice_copy::Language;
use jiff::{Timestamp, tz::TimeZone};

/// A quote selected for the offer, represented without decimal parsing or floats.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct OfferQuote<'a> {
    pub total_amount_cents: u64,
    pub currency: &'a str,
}

/// Optional RFC 3339 schedule and IANA zone used in the offer email.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct OfferPeriod<'a> {
    pub starts_at: &'a str,
    pub ends_at: &'a str,
    pub time_zone: &'a str,
}

/// All offer fields consumed by the content builder.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CourseOffer<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub internal: bool,
    /// Internal offers intentionally ignore this field to preserve privacy.
    pub quote: Option<OfferQuote<'a>>,
    pub period: Option<OfferPeriod<'a>>,
}

pub(crate) const PREVIEW_LIMIT: usize = 32;

/// Produce the exact localized subject and body used for course-offer notices.
pub fn course_offer_content(
    offer: &CourseOffer<'_>,
    portal_url: &str,
    language: Language,
) -> (String, String) {
    with_schedule(offer, portal_url, language, "")
}

const DEFAULT_MAIL_BRAND: &str = "Luminovia";

pub(crate) fn with_schedule(
    offer: &CourseOffer<'_>,
    portal_url: &str,
    language: Language,
    schedule: &str,
) -> (String, String) {
    with_schedule_and_brand(offer, portal_url, language, schedule, None)
}

/// Variant of `with_schedule` that substitutes a saved platform brand name
/// (falling back to `"Luminovia"` when absent or blank).
pub fn with_schedule_and_brand(
    offer: &CourseOffer<'_>,
    portal_url: &str,
    language: Language,
    schedule: &str,
    brand: Option<&str>,
) -> (String, String) {
    let german = language == Language::German;
    let title = normalize_python_whitespace(offer.title);
    let brand_name = brand
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_MAIL_BRAND);
    let subject = format!(
        "{brand_name}: {} – {title}",
        if german {
            "Neuer Kursauftrag"
        } else {
            "New course assignment"
        }
    );

    let code = title_code(&title).map(|value| {
        let label = if german { "Kurskürzel" } else { "Course code" };
        format!("{label}: {value}")
    });
    let (intro, fee) = if offer.internal {
        if german {
            (
                "Hallo! Für dein Unternehmen gibt es einen neuen internen Kursauftrag.",
                "Bitte kläre die Vergütung für diesen internen Auftrag mit deinem Unternehmen."
                    .to_owned(),
            )
        } else {
            (
                "Hi! There is a new internal course assignment for your company.",
                "Please check with your company about compensation for this internal assignment."
                    .to_owned(),
            )
        }
    } else {
        let intro = if german {
            "Hallo! Wir haben einen neuen Kursauftrag in der Stellenbörse veröffentlicht."
        } else {
            "Hi! We’ve published a new course assignment on the job board."
        };
        let fee = match offer.quote {
            None => {
                if german {
                    "Dein persönliches Honorar ist derzeit nicht verfügbar. Bitte prüfe das Angebot im Portal."
                } else {
                    "Your individual fee is currently unavailable. Please check the offer in the portal."
                }
                .to_owned()
            }
            Some(quote) => {
                let amount = format_grouped_cents(quote.total_amount_cents, german);
                let label = if german {
                    "Dein Honorar für den gesamten Auftrag"
                } else {
                    "Your fee for the entire assignment"
                };
                format!("{label}: {amount} {}", quote.currency)
            }
        };
        (intro, fee)
    };

    let period = offer
        .period
        .and_then(|period| format_period(period, german))
        .unwrap_or_default();
    let (action, preferences) = if german {
        (
            "Auftrag im Portal ansehen und anmelden:",
            "Deine E-Mail-Einstellungen kannst du im Portal ändern.",
        )
    } else {
        (
            "Sign in to view the assignment:",
            "You can change your email preferences in the portal.",
        )
    };
    let description = trim_python_whitespace(offer.description);
    let action_line = format!(
        "{action}\n{}/jobs/{}",
        portal_url.trim_end_matches('/'),
        offer.id
    );
    let mut body = String::new();
    for part in [
        intro,
        title.as_str(),
        code.as_deref().unwrap_or_default(),
        period.as_str(),
        schedule,
        description,
        fee.as_str(),
        action_line.as_str(),
        preferences,
    ] {
        if !part.is_empty() {
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(part);
        }
    }
    body.push('\n');
    (subject, body)
}

// Only repeat a code already present in the recipient-visible title. Course
// planning notes and provisional codes are not part of this projection.
fn title_code(title: &str) -> Option<&str> {
    let (prefix, rest, bracketed) = if let Some((code, rest)) = title
        .strip_prefix('[')
        .and_then(|tail| tail.split_once("] "))
    {
        (code, rest, true)
    } else {
        let (prefix, rest) = [" – ", " — ", " - ", ": "]
            .into_iter()
            .filter_map(|separator| title.split_once(separator))
            .min_by_key(|(prefix, _)| prefix.len())?;
        (
            prefix.rsplit_once(" · ").map_or(prefix, |(_, code)| code),
            rest,
            false,
        )
    };
    if rest.is_empty()
        || !(2..=24).contains(&prefix.len())
        || !prefix.starts_with(|c: char| c.is_ascii_uppercase())
        || !prefix.ends_with(|c: char| c.is_ascii_alphanumeric())
        || !prefix
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
        || (!bracketed && !prefix.bytes().any(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some(prefix)
}

fn format_grouped_cents(cents: u64, german: bool) -> String {
    let whole = cents / 100;
    let fraction = cents % 100;
    let digits = whole.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, ch) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(if german { '.' } else { ',' });
        }
        grouped.push(ch);
    }
    if german {
        format!("{grouped},{fraction:02}")
    } else {
        format!("{grouped}.{fraction:02}")
    }
}

// Python str.isspace()/split() includes these four C0 separators in addition
// to Unicode White_Space; Rust's char::is_whitespace() does not.
fn python_whitespace(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\u{001c}'..='\u{001f}')
}

fn trim_python_whitespace(value: &str) -> &str {
    value.trim_matches(python_whitespace)
}

fn normalize_python_whitespace(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut pending_space = false;
    for ch in value.chars() {
        if python_whitespace(ch) {
            pending_space = !output.is_empty();
        } else {
            if pending_space {
                output.push(' ');
                pending_space = false;
            }
            output.push(ch);
        }
    }
    output
}

fn format_period(period: OfferPeriod<'_>, german: bool) -> Option<String> {
    let zone = TimeZone::get(period.time_zone).ok()?;
    let start = period.starts_at.parse::<Timestamp>().ok()?;
    let end = period.ends_at.parse::<Timestamp>().ok()?;
    if start >= end {
        return None;
    }
    let first = zone.to_datetime(start);
    let last = zone.to_datetime(end);
    let label = if german {
        "Durchführungszeitraum"
    } else {
        "Course period"
    };
    let (first_date, last_date) = if german {
        (
            format!(
                "{:02}.{:02}.{:04} {:02}:{:02}",
                first.day(),
                first.month(),
                first.year(),
                first.hour(),
                first.minute()
            ),
            format!(
                "{:02}.{:02}.{:04} {:02}:{:02}",
                last.day(),
                last.month(),
                last.year(),
                last.hour(),
                last.minute()
            ),
        )
    } else {
        (
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                first.year(),
                first.month(),
                first.day(),
                first.hour(),
                first.minute()
            ),
            format!(
                "{:04}-{:02}-{:02} {:02}:{:02}",
                last.year(),
                last.month(),
                last.day(),
                last.hour(),
                last.minute()
            ),
        )
    };
    Some(format!(
        "{label}: {first_date} – {last_date} ({})",
        period.time_zone
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_offer_matches_worker_across_dst_and_groups_leading_zero_cents() {
        let offer = CourseOffer {
            id: "offer-id",
            title: "\u{001c}  Advanced\t Rust \u{001f} Training ",
            description: "\u{001c}\nBuild reliable systems.\u{001f}",
            internal: false,
            quote: Some(OfferQuote {
                total_amount_cents: 1_234_567_805,
                currency: "EUR",
            }),
            period: Some(OfferPeriod {
                starts_at: "2026-03-29T00:55:00Z",
                ends_at: "2026-03-29T01:05:00Z",
                time_zone: "Europe/Berlin",
            }),
        };
        let (subject, body) =
            course_offer_content(&offer, "https://portal.example", Language::English);
        assert_eq!(
            subject,
            "Luminovia: New course assignment – Advanced Rust Training"
        );
        assert_eq!(
            body,
            "Hi! We’ve published a new course assignment on the job board.\n\nAdvanced Rust Training\n\nCourse period: 2026-03-29 01:55 – 2026-03-29 03:05 (Europe/Berlin)\n\nBuild reliable systems.\n\nYour fee for the entire assignment: 12,345,678.05 EUR\n\nSign in to view the assignment:\nhttps://portal.example/jobs/offer-id\n\nYou can change your email preferences in the portal.\n"
        );
        assert!(body.contains("12,345,678.05 EUR"));
    }

    #[test]
    fn label_only_delimited_codes_and_keep_full_title() {
        for (title, code) in [
            ("GFU · S7011 – Software-Architektur", "S7011"),
            ("[PTEP] Zertifizierung", "PTEP"),
            ("AZ-104: Microsoft Azure", "AZ-104"),
        ] {
            let offer = CourseOffer {
                id: "offer-id",
                title,
                description: "Details",
                internal: false,
                quote: None,
                period: None,
            };
            let (subject, body) =
                course_offer_content(&offer, "https://portal.example", Language::English);
            assert!(subject.ends_with(title));
            assert!(body.contains(&format!("{title}\n\nCourse code: {code}\n")));
        }
        for title in [
            "Advanced Rust",
            "2027 – Cloud",
            "Team 2 – English",
            "RUST – Beginner",
            "[DRAFT]",
            "A1/B2: Skills",
        ] {
            assert_eq!(title_code(title), None);
        }
    }

    #[test]
    fn german_internal_offer_omits_quote_and_uses_python_whitespace_rules() {
        let offer = CourseOffer {
            id: "offer-id",
            title: "  Team\u{001d}Kurs\n  ",
            description: " \u{001e}Beschreibung\u{001f} ",
            internal: true,
            quote: Some(OfferQuote {
                total_amount_cents: 987_654_321,
                currency: "USD",
            }),
            period: None,
        };
        let (subject, body) =
            course_offer_content(&offer, "https://portal.example/", Language::German);
        assert_eq!(subject, "Luminovia: Neuer Kursauftrag – Team Kurs");
        assert!(body.contains("Team Kurs\n\nBeschreibung"));
        assert!(body.contains(
            "Bitte kläre die Vergütung für diesen internen Auftrag mit deinem Unternehmen."
        ));
        assert!(!body.contains("USD"));
        assert!(!body.contains("987.654.321"));
        assert!(body.contains("https://portal.example/jobs/offer-id"));
    }

    #[test]
    fn missing_public_quote_has_worker_fallback_copy() {
        let offer = CourseOffer {
            id: "offer-id",
            title: "Course",
            description: "Details",
            internal: false,
            quote: None,
            period: None,
        };
        let (_, body) = course_offer_content(&offer, "https://portal.example", Language::English);
        assert!(body.contains(
            "Your individual fee is currently unavailable. Please check the offer in the portal."
        ));
    }

    #[test]
    fn invalid_or_missing_period_is_omitted_without_fallback_dates() {
        let offer = CourseOffer {
            id: "offer-id",
            title: "Course",
            description: "Details",
            internal: false,
            quote: None,
            period: Some(OfferPeriod {
                starts_at: "2026-04-01T10:00:00Z",
                ends_at: "2026-04-01T09:00:00Z",
                time_zone: "Europe/Berlin",
            }),
        };
        let (_, body) = course_offer_content(&offer, "https://portal.example", Language::English);
        assert!(!body.contains("Course period"));
        assert!(!body.contains("2026-04-01"));
    }

    #[test]
    fn with_schedule_and_brand_uses_saved_brand_and_defaults_to_luminovia() {
        let offer = CourseOffer {
            id: "offer-id",
            title: "Course",
            description: "Details",
            internal: false,
            quote: None,
            period: None,
        };
        let (custom, _) = with_schedule_and_brand(
            &offer,
            "https://portal.example",
            Language::English,
            "",
            Some("  Acme Academy  "),
        );
        assert_eq!(custom, "Acme Academy: New course assignment – Course");
        let (blank, _) = with_schedule_and_brand(
            &offer,
            "https://portal.example",
            Language::German,
            "",
            Some("   "),
        );
        assert_eq!(blank, "Luminovia: Neuer Kursauftrag – Course");
    }
}
