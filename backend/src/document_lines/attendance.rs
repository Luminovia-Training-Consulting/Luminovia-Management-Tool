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
                if !attendance["arrival_at"].is_null() || !attendance["departure_at"].is_null() {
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
