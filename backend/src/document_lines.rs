//! Present only fields selected by the authenticated document projections.
//! The PDF adapter embeds fonts and performs final Unicode normalization.
use serde_json::Value;

mod assignment {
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
}
mod attendance {
    use jiff::{Timestamp, tz::TimeZone};
    use serde_json::Value;
    use std::collections::HashMap;

    fn array(value: &Value) -> &[Value] {
        value.as_array().map_or(&[], Vec::as_slice)
    }

    fn timestamp(value: &Value, zone: &TimeZone) -> Option<String> {
        if value.is_null() {
            return Some("-".to_owned());
        }
        let raw = value.as_str()?;
        let instant: Timestamp = raw.parse().ok()?;
        let local = instant.to_zoned_datetime(zone.clone());
        let month = match local.month() {
            1 => "Jan.",
            2 => "Feb.",
            3 => "März",
            4 => "Apr.",
            5 => "Mai",
            6 => "Juni",
            7 => "Juli",
            8 => "Aug.",
            9 => "Sept.",
            10 => "Okt.",
            11 => "Nov.",
            12 => "Dez.",
            _ => return None,
        };
        let seconds = local.offset().seconds();
        let offset = if seconds == 0 {
            String::new()
        } else {
            format!(
                "{}{:02}:{:02}",
                if seconds < 0 { '-' } else { '+' },
                seconds.abs() / 3600,
                seconds.abs() / 60 % 60
            )
        };
        Some(format!(
            "{}. {month} {}, {:02}:{:02} GMT{offset}",
            local.day(),
            local.year(),
            local.hour(),
            local.minute()
        ))
    }

    fn status(value: &Value) -> &'static str {
        match super::printable(value).as_str() {
            "present" => "Anwesend / Present",
            "absent" => "Abwesend / Absent",
            "excused" => "Entschuldigt / Excused",
            _ => "Nicht erfasst / Not marked",
        }
    }

    pub(super) fn lines(facts: &Value) -> Option<Vec<String>> {
        let sessions = array(&facts["sessions"]);
        let roster = array(&facts["roster"]);
        let exact = facts["report_scope"] == "session";
        let exact_session_id = if exact {
            if sessions.len() != 1 {
                return None;
            }
            Some(sessions[0]["id"].as_str()?)
        } else {
            None
        };
        let zone = if exact {
            Some(TimeZone::get(facts["time_zone"].as_str()?).ok()?)
        } else {
            None
        };
        let mut lines = vec![
            format!("Kurs / Course: {}", super::printable(&facts["course"])),
            format!("Kurs-ID / Course ID: {}", super::printable(&facts["id"])),
        ];
        let mut starts_by_session = HashMap::<&str, &Value>::new();
        if !exact {
            for session in sessions {
                if let Some(id) = session["id"].as_str() {
                    starts_by_session.entry(id).or_insert(&session["starts_at"]);
                }
            }
        }
        if exact {
            let null = Value::Null;
            let session = sessions.first();
            let start = session.map_or(&null, |v| &v["starts_at"]);
            let end = session.map_or(&null, |v| &v["ends_at"]);
            let session_id = session.map_or(&null, |v| &v["id"]);
            let start_time = timestamp(start, zone.as_ref()?)?;
            let end_time = timestamp(end, zone.as_ref()?)?;
            lines.extend([
                format!("Termin-ID / Session ID: {}", super::printable(session_id)),
                format!(
                    "Zeitzone / Time zone: {}",
                    super::printable(&facts["time_zone"])
                ),
                format!("Termin / Session: {start_time} - {end_time}"),
            ]);
        }
        for person in roster {
            let name = super::printable(&person["name"]);
            let participant = if exact && name.trim().is_empty() {
                super::printable(&person["user_id"])
            } else {
                name
            };
            lines.push(String::new());
            lines.push(format!("Teilnehmende Person / Participant: {participant}"));
            for attendance in array(&person["sessions"]) {
                if exact {
                    if attendance["session_id"].as_str() != exact_session_id {
                        return None;
                    }
                    lines.push(format!(
                        "Status: {} | {} min",
                        status(&attendance["status"]),
                        super::printable(&attendance["minutes"])
                    ));
                    if !attendance["arrival_at"].is_null() || !attendance["departure_at"].is_null()
                    {
                        lines.push(format!(
                            "Ankunft / Arrival: {}",
                            timestamp(&attendance["arrival_at"], zone.as_ref()?)?
                        ));
                        lines.push(format!(
                            "Ende / Departure: {}",
                            timestamp(&attendance["departure_at"], zone.as_ref()?)?
                        ));
                    }
                } else {
                    let null = Value::Null;
                    let start = attendance["session_id"]
                        .as_str()
                        .and_then(|id| starts_by_session.get(id).copied())
                        .unwrap_or(&null);
                    lines.push(format!(
                        "{} | {} | {} min",
                        super::printable(start),
                        super::printable(&attendance["state"]),
                        super::printable(&attendance["minutes"])
                    ));
                }
            }
        }
        lines.extend([
        String::new(),
        "Selbstmeldungen sind keine bestätigte Anwesenheit. / Self-reports are not verified attendance."
            .to_owned(),
    ]);
        Some(lines)
    }
}
mod completion {
    use serde_json::Value;

    pub(super) fn lines(facts: &Value) -> Vec<String> {
        let quiz = if facts
            .get("quiz_passed")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            "Bestanden / Passed"
        } else if facts.get("quiz_version").is_none_or(Value::is_null) {
            "Nicht vorgesehen / Not required"
        } else {
            "Nicht bestanden / Not passed"
        };

        vec![
        format!("Teilnehmende Person / Participant: {}", super::printable(&facts["participant"])),
        format!("Kurs / Course: {}", super::printable(&facts["course"])),
        format!("Zeitraum / Period: {} - {}", super::printable(&facts["starts_at"]), super::printable(&facts["ends_at"])),
        format!("Zeitzone / Time zone: {}", super::printable(&facts["time_zone"])),
        format!("Geprüfte Anwesenheit / Verified attendance: {} Minuten / minutes", super::printable(&facts["verified_minutes"])),
        format!("Quiznachweis / Quiz evidence: {quiz}"),
        format!("Ausgestellt / Issued: {}", super::printable(&facts["issued_at"])),
        format!("Nachweis-ID / Record ID: {}", super::printable(&facts["id"])),
        "Dieses Dokument bestätigt ausschließlich die gespeicherten Teilnahmefakten.".to_owned(),
        "This document records the stored participation facts only.".to_owned(),
        "Keine qualifizierte Signatur oder externe Zertifizierung. / No qualified signature or external certification.".to_owned(),
    ]
    }
}
mod statement {
    use serde_json::Value;

    use super::printable;

    fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
        value.get(key).unwrap_or(&Value::Null)
    }

    fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
        value
            .get(key)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }

    fn truthy(value: &Value) -> bool {
        match value {
            Value::Null => false,
            Value::Bool(value) => *value,
            Value::Number(value) => value.as_f64().is_some_and(|number| number != 0.0),
            Value::String(value) => !value.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
        }
    }

    pub(super) fn lines(data: &Value, hash: &str) -> Vec<String> {
        let mut result = vec![
            format!(
                "Konto / Account: {}",
                printable(field(data, "account_name"))
            ),
            format!(
                "Zeitraum / Period: {} - {} (Ende exklusiv / end exclusive)",
                printable(field(data, "from")),
                printable(field(data, "until")),
            ),
            format!("Umfang / Scope: {}", printable(field(data, "scope"))),
        ];
        for item in items(data, "claims") {
            result.push(String::new());
            result.push(format!(
                "Kurs / Course: {}",
                printable(field(item, "title"))
            ));
            result.push(format!(
                "Auftraggeber / Customer: {}",
                printable(field(item, "customer_name"))
            ));
            result.push(format!(
                "Dozierende Person / Lecturer: {}",
                printable(field(item, "lecturer_name"))
            ));
            result.push(format!(
                "Übernommen / Accepted: {} | {}",
                printable(field(item, "accepted_at")),
                printable(field(item, "status")),
            ));
            result.push(format!(
                "Honorar / Accepted rate: {} {} | {}",
                printable(field(item, "amount")),
                printable(field(item, "currency")),
                printable(field(item, "rate_unit")),
            ));
            result.push(format!(
                "Gesamthonorar / Accepted total: {} {}",
                printable(field(item, "total_amount")),
                printable(field(item, "currency")),
            ));
            if item.get("terms_version").is_some() {
                result.push(format!(
                    "Konditionenfassung / Terms version: {}",
                    printable(field(item, "terms_version")),
                ));
            }
            let sessions = match item.get("sessions").and_then(Value::as_array) {
                Some(values) => values.iter().collect::<Vec<_>>(),
                None if truthy(field(item, "starts_at")) => vec![item],
                None => Vec::new(),
            };
            for session in sessions {
                let timezone = item
                    .get("time_zone")
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| field(data, "time_zone"));
                let mut line = format!(
                    "{} - {} | {}",
                    printable(field(session, "starts_at")),
                    printable(field(session, "ends_at")),
                    printable(timezone),
                );
                if truthy(field(session, "released_at")) {
                    line.push_str(" | freigegeben / released");
                }
                result.push(line);
            }
            result.push(format!(
                "Rechnungsstatus / Invoice state: {}",
                printable(
                    item.get("invoice_status")
                        .filter(|v| !v.is_null())
                        .unwrap_or_else(|| field(item, "stage"))
                ),
            ));
        }
        result.push(String::new());
        for item in items(data, "totals") {
            result.push(format!(
            "Währung / Currency: {} | erwartet / expected: {} | abgeschlossen / completed: {} | abgerechnet / invoiced: {} | bezahlt / paid: {}",
            printable(field(item, "currency")), printable(field(item, "expected")),
            printable(field(item, "completed")), printable(field(item, "invoiced")), printable(field(item, "paid")),
        ));
        }
        for item in items(data, "approved_minutes") {
            result.push(format!(
                "Auftrag / Assignment {} | geprüfte Minuten / approved minutes: {}",
                printable(field(item, "claim_id")),
                printable(field(item, "minutes")),
            ));
        }
        result.push(String::new());
        result.push(format!("Nachweis-Hash / Record hash: {hash}"));
        result.push("Keine Steuerberechnung, Zahlung oder qualifizierte Signatur. / No tax calculation, payment or qualified signature.".to_owned());
        result
    }
}
fn printable(value: &Value) -> String {
    match value {
        Value::String(s) => s
            .chars()
            .filter(|c| !matches!(*c,'\0'..='\x08'|'\x0b'|'\x0c'|'\x0e'..='\x1f'|'\x7f'))
            .collect(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "Ja / Yes".into(),
        Value::Bool(false) => "Nein / No".into(),
        _ => "-".into(),
    }
}

pub fn assignment(data: &Value, hash: &str, locale: Option<&str>) -> Vec<String> {
    assignment::lines(data, hash, locale)
}
pub fn statement(data: &Value, hash: &str) -> Vec<String> {
    statement::lines(data, hash)
}
pub fn course(facts: &Value, completion: bool) -> Option<Vec<String>> {
    if completion {
        Some(completion::lines(facts))
    } else {
        attendance::lines(facts)
    }
}

/// Renders qualification passport PDF lines directly from the public RPC JSON facts.
pub fn render_passport_lines(data: &Value, hash: &str) -> Option<Vec<String>> {
    use crate::qualification_passport as doc;
    let profile = &data["self_declared"];
    let languages: Vec<_> = profile["languages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let entries = data["qualifications"].as_array()?;
    let versions: Vec<_> = entries
        .iter()
        .map(|q| {
            (
                q["record_version"].as_i64().map(|n| n.to_string()),
                q["current_evidence"]["version"]
                    .as_i64()
                    .map(|n| n.to_string()),
            )
        })
        .collect();
    let mut qualifications = Vec::with_capacity(entries.len());
    for (q, (record, version)) in entries.iter().zip(&versions) {
        let ev = &q["current_evidence"];
        let att = &q["attestation"];
        qualifications.push(doc::Qualification {
            label_de: q["label_de"].as_str(),
            label_en: q["label_en"].as_str(),
            status: q["status"].as_str()?,
            archived: q["archived"].as_bool()?,
            valid_until: q["valid_until"].as_str(),
            record_version: record.as_deref(),
            current_evidence_status: q["current_evidence_status"].as_str()?,
            current_evidence: ev.is_object().then(|| doc::CurrentEvidence {
                name: ev["name"].as_str(),
                version: version.as_deref(),
                sha256: ev["sha256"].as_str(),
                bound_at: ev["bound_at"].as_str(),
            }),
            attestation: att.is_object().then(|| doc::Attestation {
                at: att["at"].as_str(),
                basis: att["basis"].as_str().unwrap_or_default(),
                verified: att["verified"].as_bool().unwrap_or(false),
                evidence_sha256: att["evidence_sha256"].as_str(),
                evidence_withdrawn: att["evidence_withdrawn"].as_bool().unwrap_or(false),
            }),
        });
    }
    doc::passport_lines(&doc::Passport {
        hash,
        locale: data["locale"].as_str()?,
        document_type: data["type"].as_str()?,
        display_name: data["display_name"].as_str(),
        issued_at: data["issued_at"].as_str(),
        time_zone: data["time_zone"].as_str(),
        self_declared: doc::SelfDeclared {
            country: profile["country"].as_str(),
            languages: &languages,
            teaching_experience: profile["teaching_experience"].as_str(),
        },
        qualifications: &qualifications,
    })
    .ok()
}
