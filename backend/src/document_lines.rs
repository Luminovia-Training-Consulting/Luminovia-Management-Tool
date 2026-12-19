//! Present only fields selected by the authenticated document projections.
//! The PDF adapter embeds fonts and performs final Unicode normalization.
use serde_json::Value;

mod assignment;
mod attendance;
mod completion;
mod statement;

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
