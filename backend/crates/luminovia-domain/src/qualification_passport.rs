//! Pure rendering of an authorized qualification-passport facts projection.
//!
//! This module accepts only the fields needed for the human-readable export.
//! It does not fetch records, authorize a caller, or change qualification state.

/// Localized text for a passport, borrowing all caller-owned facts.
#[derive(Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QualificationPassport"))]
pub struct Passport<'a> {
    pub hash: &'a str,
    pub locale: &'a str,
    pub document_type: &'a str,
    pub display_name: Option<&'a str>,
    pub issued_at: Option<&'a str>,
    pub time_zone: Option<&'a str>,
    pub self_declared: SelfDeclared<'a>,
    pub qualifications: &'a [Qualification<'a>],
}

#[derive(Clone, Copy, Default)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QualificationSelfDeclared"))]
pub struct SelfDeclared<'a> {
    pub country: Option<&'a str>,
    pub languages: &'a [&'a str],
    pub teaching_experience: Option<&'a str>,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QualificationEntry"))]
pub struct Qualification<'a> {
    pub label_de: Option<&'a str>,
    pub label_en: Option<&'a str>,
    pub status: &'a str,
    pub archived: bool,
    pub valid_until: Option<&'a str>,
    pub record_version: Option<&'a str>,
    pub current_evidence_status: &'a str,
    pub current_evidence: Option<CurrentEvidence<'a>>,
    pub attestation: Option<Attestation<'a>>,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QualificationEvidence"))]
pub struct CurrentEvidence<'a> {
    pub name: Option<&'a str>,
    pub version: Option<&'a str>,
    pub sha256: Option<&'a str>,
    pub bound_at: Option<&'a str>,
}

#[derive(Clone, Copy)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QualificationAttestation"))]
pub struct Attestation<'a> {
    pub at: Option<&'a str>,
    pub basis: &'a str,
    pub verified: bool,
    pub evidence_sha256: Option<&'a str>,
    pub evidence_withdrawn: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QualificationPassportError"))]
pub enum PassportError {
    InvalidDocumentFacts,
}

/// Render lines equivalent to `passportLines` in the TypeScript source.
pub fn passport_lines(passport: &Passport<'_>) -> Result<Vec<String>, PassportError> {
    if passport.document_type != "qualification_passport"
        || !matches!(passport.locale, "de" | "en")
        || passport.hash.len() != 64
        || !passport
            .hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(PassportError::InvalidDocumentFacts);
    }
    let de = passport.locale == "de";
    let label = |german: &'static str, english: &'static str| if de { german } else { english };
    let text = |value: Option<&str>| match value {
        None | Some("") => "-".to_owned(),
        Some(value) => value.to_owned(),
    };
    let mut lines = vec![
        format!(
            "{}: {}",
            label("Person", "Person"),
            text(passport.display_name)
        ),
        format!(
            "{}: {}",
            label("Erstellt", "Generated"),
            text(passport.issued_at)
        ),
        format!(
            "{}: {}",
            label("Zeitzone des Profils", "Profile time zone"),
            text(passport.time_zone)
        ),
        String::new(),
        label(
            "Selbstauskunft - nicht geprüft",
            "Self-declarations - unverified",
        )
        .to_owned(),
        format!(
            "{}: {}",
            label("Land", "Country"),
            text(passport.self_declared.country)
        ),
        format!(
            "{}: {}",
            label("Sprachen", "Languages"),
            if passport.self_declared.languages.is_empty() {
                "-".to_owned()
            } else {
                passport.self_declared.languages.join(", ")
            }
        ),
        format!(
            "{}: {}",
            label(
                "Lehrerfahrung (eigene Angabe)",
                "Teaching experience (own statement)"
            ),
            text(passport.self_declared.teaching_experience)
        ),
        String::new(),
        label("Ausgewählte Fachgebiete", "Selected expertise").to_owned(),
    ];
    if passport.qualifications.is_empty() {
        lines.push(label("Keine Fachgebiete ausgewählt.", "No expertise selected.").to_owned());
    }
    for entry in passport.qualifications {
        lines.push(String::new());
        lines.push(text(if de { entry.label_de } else { entry.label_en }));
        let state = match (de, entry.status) {
            (true, "verified") => "Geprüft",
            (true, "unverified") => "Ungeprüft",
            (true, "expired") => "Abgelaufen",
            (false, "verified") => "Verified",
            (false, "unverified") => "Unverified",
            (false, "expired") => "Expired",
            _ => "-",
        };
        lines.push(format!(
            "{}: {}{}",
            label("Status", "State"),
            state,
            if entry.archived {
                label(
                    " | Katalogeintrag archiviert",
                    " | Catalogue entry archived",
                )
            } else {
                ""
            }
        ));
        lines.push(format!(
            "{}: {}",
            label("Gültig bis", "Valid until"),
            text(entry.valid_until)
        ));
        lines.push(format!(
            "{}: {}",
            label("Datensatzversion", "Record version"),
            text(entry.record_version)
        ));
        let evidence_state = match (de, entry.current_evidence_status) {
            (true, "available") => "Verfügbar",
            (true, "none") => "Keine aktuelle Bindung",
            (true, "withdrawn") => "Zurückgezogen",
            (true, "unavailable") => "Nicht verfügbar",
            (false, "available") => "Available",
            (false, "none") => "No current binding",
            (false, "withdrawn") => "Withdrawn",
            (false, "unavailable") => "Unavailable",
            _ => "-",
        };
        lines.push(format!(
            "{}: {}",
            label("Aktueller Nachweis", "Current evidence"),
            evidence_state
        ));
        if let Some(evidence) = entry.current_evidence {
            lines.push(format!(
                "{}: {} | {}",
                label("Datei und Version", "File and version"),
                text(evidence.name),
                text(evidence.version)
            ));
            lines.push(format!("SHA-256: {}", text(evidence.sha256)));
            lines.push(format!(
                "{}: {}",
                label("Gebunden am", "Bound at"),
                text(evidence.bound_at)
            ));
        }
        if let Some(attestation) = entry.attestation {
            let basis = match attestation.basis {
                "document_evidence" => label(
                    "Dokumentierte Zertifikatsversion",
                    "Recorded certificate version",
                ),
                "management_attestation" => label(
                    "Organisatorische Prüfentscheidung",
                    "Management attestation",
                ),
                _ => label("Nicht dokumentiert", "Not recorded"),
            };
            lines.push(format!(
                "{}: {} | {}",
                label("Letzte Prüfentscheidung", "Last attestation"),
                text(attestation.at),
                if attestation.verified {
                    label("Bestätigt", "Confirmed")
                } else {
                    label("Nicht bestätigt", "Not confirmed")
                }
            ));
            lines.push(format!(
                "{}: {}",
                label("Historische Prüfgrundlage", "Historical attestation basis"),
                basis
            ));
            if attestation
                .evidence_sha256
                .is_some_and(|value| !value.is_empty())
            {
                lines.push(format!(
                    "{}: {}",
                    label("Historischer Nachweis-Hash", "Historical evidence hash"),
                    text(attestation.evidence_sha256)
                ));
                lines.push(format!(
                    "{}: {}",
                    label(
                        "Nachweisbindung zurückgezogen",
                        "Evidence binding withdrawn"
                    ),
                    if attestation.evidence_withdrawn {
                        label("Ja", "Yes")
                    } else {
                        label("Nein", "No")
                    }
                ));
            }
        } else {
            lines.push(label("Kein Prüfzeitpunkt und keine Prüfgrundlage dokumentiert; bestehender Status wird unverändert wiedergegeben.", "No attestation date or basis is recorded; the existing state is reproduced unchanged.").to_owned());
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "{} (SHA-256): {}",
        label("Daten-Hash", "Facts hash"),
        passport.hash
    ));
    lines.push(label("Der Hash bindet diese gespeicherten Angaben; er ist keine digitale Signatur oder externe Zertifizierung.", "The hash binds these stored facts; it is not a digital signature or external certification.").to_owned());
    lines.push(label("Nachweisbindung und Prüfstatus sind getrennte Angaben. Der Export enthält keine Zertifikatsdateien und ändert keine Prüfentscheidung.", "Evidence bindings and verification states are separate facts. This export contains no certificate files and changes no attestation.").to_owned());
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const EVIDENCE_HASH: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn fixture(locale: &'static str) -> Passport<'static> {
        Passport {
            hash: HASH,
            locale,
            document_type: "qualification_passport",
            display_name: Some("Fictional Müller - Μαρία - Мария"),
            issued_at: Some("2026-11-16T04:50:00Z"),
            time_zone: Some("Europe/Berlin"),
            self_declared: SelfDeclared {
                country: Some("Deutschland"),
                languages: &["Deutsch", "English"],
                teaching_experience: Some(
                    "Eigene Lehrerfahrung; kein automatisch erzeugter Bildungsabschluss.",
                ),
            },
            qualifications: &[],
        }
    }

    #[test]
    fn exact_german_full_lines_and_empty_value_semantics() {
        let mut p = fixture("de");
        let qualifications = [
            Qualification {
                label_de: Some("Linux Administration"),
                label_en: Some("Linux administration"),
                status: "verified",
                archived: true,
                valid_until: Some(""),
                record_version: Some("3"),
                current_evidence_status: "available",
                current_evidence: Some(CurrentEvidence {
                    name: Some("Fictional-Zertifikat.pdf"),
                    version: Some("2"),
                    sha256: Some(EVIDENCE_HASH),
                    bound_at: Some("2026-11-01T10:00:00Z"),
                }),
                attestation: Some(Attestation {
                    at: Some("2026-11-02T10:00:00Z"),
                    basis: "document_evidence",
                    verified: true,
                    evidence_sha256: Some(EVIDENCE_HASH),
                    evidence_withdrawn: false,
                }),
            },
            Qualification {
                label_de: Some("Historisches Fachgebiet"),
                label_en: Some("Historical expertise"),
                status: "expired",
                archived: false,
                valid_until: Some("2025-01-01T00:00:00Z"),
                record_version: Some("0"),
                current_evidence_status: "none",
                current_evidence: None,
                attestation: None,
            },
        ];
        p.qualifications = &qualifications;
        assert_eq!(passport_lines(&p).expect("valid facts"), vec!["Person: Fictional Müller - Μαρία - Мария", "Erstellt: 2026-11-16T04:50:00Z", "Zeitzone des Profils: Europe/Berlin", "", "Selbstauskunft - nicht geprüft", "Land: Deutschland", "Sprachen: Deutsch, English", "Lehrerfahrung (eigene Angabe): Eigene Lehrerfahrung; kein automatisch erzeugter Bildungsabschluss.", "", "Ausgewählte Fachgebiete", "", "Linux Administration", "Status: Geprüft | Katalogeintrag archiviert", "Gültig bis: -", "Datensatzversion: 3", "Aktueller Nachweis: Verfügbar", "Datei und Version: Fictional-Zertifikat.pdf | 2", "SHA-256: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "Gebunden am: 2026-11-01T10:00:00Z", "Letzte Prüfentscheidung: 2026-11-02T10:00:00Z | Bestätigt", "Historische Prüfgrundlage: Dokumentierte Zertifikatsversion", "Historischer Nachweis-Hash: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "Nachweisbindung zurückgezogen: Nein", "", "Historisches Fachgebiet", "Status: Abgelaufen", "Gültig bis: 2025-01-01T00:00:00Z", "Datensatzversion: 0", "Aktueller Nachweis: Keine aktuelle Bindung", "Kein Prüfzeitpunkt und keine Prüfgrundlage dokumentiert; bestehender Status wird unverändert wiedergegeben.", "", "Daten-Hash (SHA-256): aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "Der Hash bindet diese gespeicherten Angaben; er ist keine digitale Signatur oder externe Zertifizierung.", "Nachweisbindung und Prüfstatus sind getrennte Angaben. Der Export enthält keine Zertifikatsdateien und ändert keine Prüfentscheidung."].iter().map(|line| line.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn english_lines_and_all_current_evidence_states_are_distinct() {
        let mut p = fixture("en");
        let qualifications = [
            Qualification {
                label_de: Some("Linux Administration"),
                label_en: Some("Linux administration"),
                status: "verified",
                archived: true,
                valid_until: Some("2027-11-16T12:00:00Z"),
                record_version: Some("3"),
                current_evidence_status: "available",
                current_evidence: Some(CurrentEvidence {
                    name: Some("Fictional-Zertifikat.pdf"),
                    version: Some("2"),
                    sha256: Some(EVIDENCE_HASH),
                    bound_at: Some("2026-11-01T10:00:00Z"),
                }),
                attestation: Some(Attestation {
                    at: Some("2026-11-02T10:00:00Z"),
                    basis: "management_attestation",
                    verified: true,
                    evidence_sha256: Some(EVIDENCE_HASH),
                    evidence_withdrawn: false,
                }),
            },
            Qualification {
                label_de: Some("Eigene Auswahl"),
                label_en: Some("Own selection"),
                status: "unverified",
                archived: false,
                valid_until: None,
                record_version: Some("0"),
                current_evidence_status: "none",
                current_evidence: None,
                attestation: None,
            },
            Qualification {
                label_de: Some("Zurückgezogen"),
                label_en: Some("Withdrawn evidence"),
                status: "expired",
                archived: false,
                valid_until: Some(""),
                record_version: Some("1"),
                current_evidence_status: "withdrawn",
                current_evidence: None,
                attestation: Some(Attestation {
                    at: Some("2026-01-02T03:04:05Z"),
                    basis: "unknown",
                    verified: false,
                    evidence_sha256: Some(""),
                    evidence_withdrawn: true,
                }),
            },
            Qualification {
                label_de: Some("Nicht verfügbar"),
                label_en: Some("Unavailable evidence"),
                status: "unknown",
                archived: false,
                valid_until: None,
                record_version: None,
                current_evidence_status: "unavailable",
                current_evidence: None,
                attestation: None,
            },
        ];
        p.qualifications = &qualifications;
        assert_eq!(passport_lines(&p).expect("valid facts"), vec![
            "Person: Fictional Müller - Μαρία - Мария", "Generated: 2026-11-16T04:50:00Z", "Profile time zone: Europe/Berlin", "", "Self-declarations - unverified", "Country: Deutschland", "Languages: Deutsch, English", "Teaching experience (own statement): Eigene Lehrerfahrung; kein automatisch erzeugter Bildungsabschluss.", "", "Selected expertise", "", "Linux administration", "State: Verified | Catalogue entry archived", "Valid until: 2027-11-16T12:00:00Z", "Record version: 3", "Current evidence: Available", "File and version: Fictional-Zertifikat.pdf | 2", "SHA-256: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "Bound at: 2026-11-01T10:00:00Z", "Last attestation: 2026-11-02T10:00:00Z | Confirmed", "Historical attestation basis: Management attestation", "Historical evidence hash: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "Evidence binding withdrawn: No", "", "Own selection", "State: Unverified", "Valid until: -", "Record version: 0", "Current evidence: No current binding", "No attestation date or basis is recorded; the existing state is reproduced unchanged.", "", "Withdrawn evidence", "State: Expired", "Valid until: -", "Record version: 1", "Current evidence: Withdrawn", "Last attestation: 2026-01-02T03:04:05Z | Not confirmed", "Historical attestation basis: Not recorded", "", "Unavailable evidence", "State: -", "Valid until: -", "Record version: -", "Current evidence: Unavailable", "No attestation date or basis is recorded; the existing state is reproduced unchanged.", "", "Facts hash (SHA-256): aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "The hash binds these stored facts; it is not a digital signature or external certification.", "Evidence bindings and verification states are separate facts. This export contains no certificate files and changes no attestation."] .iter().map(|line| line.to_string()).collect::<Vec<_>>());
    }

    #[test]
    fn validates_type_locale_and_lowercase_sha256() {
        let mut p = fixture("en");
        assert!(!passport_lines(&p).unwrap().is_empty());
        p.document_type = "other";
        assert_eq!(passport_lines(&p), Err(PassportError::InvalidDocumentFacts));
        p.document_type = "qualification_passport";
        p.locale = "EN";
        assert_eq!(passport_lines(&p), Err(PassportError::InvalidDocumentFacts));
        p.locale = "en";
        p.hash = "A";
        assert_eq!(passport_lines(&p), Err(PassportError::InvalidDocumentFacts));
    }

    #[test]
    fn preserves_javascript_string_whitespace_and_applies_truthiness_to_history_hash() {
        let mut p = fixture("en");
        p.display_name = Some(" \u{feff}\u{0085} ");
        let qualifications = [Qualification {
            label_de: None,
            label_en: Some(""),
            status: "unknown",
            archived: false,
            valid_until: None,
            record_version: None,
            current_evidence_status: "unknown",
            current_evidence: None,
            attestation: Some(Attestation {
                at: None,
                basis: "other",
                verified: false,
                evidence_sha256: Some(""),
                evidence_withdrawn: true,
            }),
        }];
        p.qualifications = &qualifications;
        let lines = passport_lines(&p).expect("valid facts");
        assert_eq!(lines[0], "Person:  \u{feff}\u{0085} ");
        assert!(!lines.contains(&"EN".to_owned()));
        assert!(lines.iter().any(|line| line == "State: -"));
        assert!(lines.iter().any(|line| line == "Current evidence: -"));
        assert!(
            lines
                .iter()
                .any(|line| line == "Historical attestation basis: Not recorded")
        );
        assert!(
            !lines
                .iter()
                .any(|line| line.starts_with("Historical evidence hash:"))
        );
    }
}
