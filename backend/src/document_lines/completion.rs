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
