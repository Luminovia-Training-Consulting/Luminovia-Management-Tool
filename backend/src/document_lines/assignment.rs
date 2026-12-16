use serde_json::Value;

fn get<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(&Value::Null)
}
fn label(de: &str, en: &str, locale: Option<&str>) -> String {
    match locale {
        Some("de") => de.to_owned(),
        Some("en") => en.to_owned(),
        _ => format!("{de} / {en}"),
    }
}
fn row(de: &str, en: &str, value: &str, locale: Option<&str>) -> String {
    format!("{}: {value}", label(de, en, locale))
}
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
fn js_number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        Value::Bool(v) => {
            if *v {
                1.0
            } else {
                0.0
            }
        }
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                0.0
            } else {
                s.parse().unwrap_or(f64::NAN)
            }
        }
        _ => f64::NAN,
    }
}
fn localized_number(value: f64, locale: Option<&str>) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value == f64::INFINITY {
        return "∞".into();
    }
    if value == f64::NEG_INFINITY {
        return "-∞".into();
    }
    let rounded = (value * 100.0).round() / 100.0;
    let raw = format!("{rounded:.2}");
    let (integer, fraction) = raw.split_once('.').unwrap_or((&raw, ""));
    let (negative, digits) = integer
        .strip_prefix('-')
        .map_or((false, integer), |v| (true, v));
    let mut grouped = String::new();
    for (index, ch) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.push(if locale == Some("de") { '.' } else { ',' });
        }
        grouped.push(ch);
    }
    let mut integer: String = grouped.chars().rev().collect();
    if negative {
        integer.insert(0, '-');
    }
    let fraction = fraction.trim_end_matches('0');
    if fraction.is_empty() {
        integer
    } else {
        format!(
            "{integer}{}{fraction}",
            if locale == Some("de") { ',' } else { '.' }
        )
    }
}
fn amount(value: &Value, data: &Value) -> String {
    format!(
        "{} {}",
        super::printable(value),
        super::printable(get(data, "currency"))
    )
}

/// Render the field-by-field assignment confirmation projection.
pub(super) fn lines(data: &Value, hash: &str, locale: Option<&str>) -> Vec<String> {
    let printable = |key: &str| super::printable(get(data, key));
    let mut reference = vec![
        row(
            "Auftragsreferenz",
            "Assignment reference",
            &printable("claim_id"),
            locale,
        ),
        row("Kurs", "Course", &printable("title"), locale),
        row(
            "Auftraggeber",
            "Customer",
            &printable("customer_name"),
            locale,
        ),
        row(
            "Dozierende Person",
            "Lecturer",
            &printable("lecturer_name"),
            locale,
        ),
        row(
            "Bestätigt am",
            "Confirmed on",
            &super::printable(if !get(data, "confirmed_at").is_null() {
                get(data, "confirmed_at")
            } else {
                get(data, "accepted_at")
            }),
            locale,
        ),
        row(
            "Auftragsfassung",
            "Assignment version",
            &printable("assignment_version"),
            locale,
        ),
        row(
            "Vertragsfassung",
            "Contract version",
            &printable("contract_version"),
            locale,
        ),
        row(
            "Konditionenfassung",
            "Terms version",
            &printable("terms_version"),
            locale,
        ),
    ];
    let status = match get(data, "status").as_str() {
        Some("confirmed") => label("Bestätigt", "Confirmed", locale),
        Some("cancelled") => label("Storniert", "Cancelled", locale),
        _ => printable("status"),
    };
    let delivery = match get(data, "delivery_type").as_str() {
        Some("onsite") => Some(label("Präsenz", "On-site", locale)),
        Some("hybrid") => Some(label("Hybrid", "Hybrid", locale)),
        Some("mixed") => Some(label("Gemischt", "Mixed", locale)),
        Some("online") => Some("Online".into()),
        _ => None,
    };
    let sessions = get(data, "sessions")
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut details = vec![row("Status", "Status", &status, locale)];
    if let Some(delivery) = delivery {
        details.push(row(
            "Durchführungsform",
            "Delivery format",
            &delivery,
            locale,
        ));
    }
    if truthy(get(data, "physical_location")) {
        details.push(row(
            "Unterrichtsort",
            "Teaching location",
            &printable("physical_location"),
            locale,
        ));
    }
    if !get(data, "planned_minutes").is_null() {
        let hours = localized_number(
            js_number(get(data, "planned_minutes")) / 60.0,
            if locale == Some("de") {
                Some("de")
            } else {
                Some("en")
            },
        );
        details.push(row("Geplante Stunden", "Scheduled hours", &hours, locale));
    }
    let teaching_minutes = js_number(get(data, "paid_teaching_minutes"));
    let unit_minutes = js_number(get(data, "teaching_unit_minutes"));
    if !get(data, "paid_teaching_minutes").is_null() {
        details.push(row(
            "Vergütete Unterrichtsminuten",
            "Paid teaching minutes",
            &teaching_minutes.to_string(),
            locale,
        ));
    }
    if !get(data, "paid_teaching_minutes").is_null() && unit_minutes > 0.0 {
        let units = localized_number(
            teaching_minutes / unit_minutes,
            if locale == Some("de") {
                Some("de")
            } else {
                Some("en")
            },
        );
        let text = format!("{units} ({} min)", unit_minutes);
        details.push(row("Unterrichtseinheiten", "Teaching units", &text, locale));
    }
    if !get(data, "total_amount").is_null() {
        let accepted = format!(
            "{} | {}",
            amount(get(data, "amount"), data),
            printable("rate_unit")
        );
        details.push(row("Honorar", "Accepted rate", &accepted, locale));
        details.push(row(
            "Gesamthonorar",
            "Accepted total",
            &amount(get(data, "total_amount"), data),
            locale,
        ));
        if let Some(items) = get(data, "additional_compensation").as_array() {
            for item in items {
                let kind = if truthy(get(item, "label")) {
                    get(item, "label")
                } else {
                    get(item, "kind")
                };
                let text = format!(
                    "{} · {}",
                    super::printable(kind),
                    amount(get(item, "amount"), data)
                );
                details.push(row(
                    "Zusatzvergütung",
                    "Additional compensation",
                    &text,
                    locale,
                ));
            }
        }
    }
    let mut out = Vec::new();
    out.append(&mut reference);
    out.append(&mut details);
    out.push(String::new());
    for session in sessions {
        let mut line = format!(
            "{} - {} | {}",
            super::printable(get(&session, "starts_at")),
            super::printable(get(&session, "ends_at")),
            printable("time_zone")
        );
        if truthy(get(&session, "released_at")) {
            line.push_str(" | ");
            line.push_str(&label("Freigegeben", "Released", locale));
        }
        out.push(line);
    }
    if truthy(get(data, "instructions")) {
        out.push(String::new());
        out.push(row(
            "Hinweise",
            "Instructions",
            &printable("instructions"),
            locale,
        ));
    }
    if truthy(get(data, "terms")) {
        out.push(String::new());
        out.push(row("Konditionen", "Terms", &printable("terms"), locale));
    }
    out.push(String::new());
    out.push(row("Nachweis-Hash", "Record hash", hash, locale));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn localized_assignment_scope_omits_finance_fields() {
        let data = json!({
            "claim_id":"019a1500-5678-4000-8000-123456789012", "title":"Fictional workshop",
            "customer_name":"Fictional customer", "lecturer_name":"Fictional lecturer",
            "confirmed_at":"2026-11-20T00:00:00Z", "assignment_version":2, "terms_version":3,
            "contract_version":4, "status":"confirmed", "delivery_type":"hybrid",
            "physical_location":"Fictional Classroom", "time_zone":"Australia/Brisbane",
            "planned_minutes":270, "paid_teaching_minutes":225, "teaching_unit_minutes":45,
            "amount":"400.00", "total_amount":"450.00", "currency":"AUD",
            "additional_compensation":[{"label":"Fictional travel","amount":"50.00"}],
            "sessions":[{"starts_at":"2026-11-22T00:00:00Z","ends_at":"2026-11-22T04:30:00Z"}],
            "agreed_customer":"9001.00", "contract_margin":"9002.00"
        });
        let german = lines(&data, &"f".repeat(64), Some("de")).join("\n");
        let english = lines(&data, &"f".repeat(64), Some("en")).join("\n");
        assert!(german.contains("Auftragsreferenz: 019a1500-5678-4000-8000-123456789012"));
        assert!(german.contains("Auftragsfassung: 2"));
        assert!(german.contains("Unterrichtseinheiten: 5 (45 min)"));
        assert!(english.contains("Teaching location: Fictional Classroom"));
        assert!(english.contains("Additional compensation: Fictional travel · 50.00 AUD"));
        assert!(english.contains("Scheduled hours: 4.5"));
        assert!(!german.contains("9001.00") && !english.contains("9002.00"));
    }
}
