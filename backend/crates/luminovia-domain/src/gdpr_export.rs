//! Pure GDPR/DSGVO data-export bundle assembly, statutory retention notices,
//! and account deletion request validation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::canonical_json::canonical_digest;

/// Versioned schema identifier embedded in every GDPR export bundle.
pub const GDPR_EXPORT_SCHEMA: &str = "luminovia.gdpr-export/1";

const CONFIRMATION_PHRASE_DE: &str = "KONTO LÖSCHEN";
const CONFIRMATION_PHRASE_EN: &str = "DELETE ACCOUNT";
const MAX_REASON_CHARS: usize = 1000;

/// Statutory retention notice explaining why specific record categories cannot be erased immediately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetentionNotice {
    pub category: String,
    pub legal_basis: String,
    pub retention_years: u16,
    pub description_de: String,
    pub description_en: String,
}

/// Deterministic GDPR data-export envelope signed with a canonical SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GdprExportBundle {
    pub schema_version: String,
    pub exported_at: String,
    pub actor_id: String,
    pub sha256: String,
    pub sections: BTreeMap<String, Value>,
    pub retention_notices: Vec<RetentionNotice>,
}

/// User-submitted payload requesting account erasure under GDPR Art. 17.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GdprDeletionRequestInput {
    pub confirmation_phrase: String,
    #[serde(default)]
    pub reason: Option<String>,
    pub acknowledge_legal_retention: bool,
}

/// Validated account deletion request ready for downstream persistence and anonymization workflows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidatedGdprDeletionRequest {
    pub actor_confirmation: String,
    pub reason: String,
    pub retention_notices: Vec<RetentionNotice>,
}

/// Errors returned during GDPR export assembly or deletion-request validation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GdprError {
    #[error("GDPR field {0} must not be empty")]
    EmptyField(&'static str),
    #[error("GDPR field {0} contains control characters")]
    InvalidControlChar(&'static str),
    #[error("GDPR export section key must be non-empty without control characters")]
    InvalidSectionKey,
    #[error("failed to serialize GDPR export bundle")]
    SerializationFailed,
    #[error("confirmation phrase must be exactly \"KONTO LÖSCHEN\" or \"DELETE ACCOUNT\"")]
    InvalidConfirmationPhrase,
    #[error("statutory legal retention notice must be acknowledged before requesting deletion")]
    RetentionNotAcknowledged,
    #[error("deletion reason length {len} exceeds limit {max} characters")]
    ReasonTooLong { len: usize, max: usize },
    #[error("deletion reason contains disallowed control characters")]
    InvalidReason,
}

#[derive(Serialize)]
struct DigestPayload<'a> {
    schema_version: &'a str,
    exported_at: &'a str,
    actor_id: &'a str,
    sections: &'a BTreeMap<String, Value>,
    retention_notices: &'a [RetentionNotice],
}

/// Return the default German and EU statutory retention notices attached to GDPR exports
/// and account-deletion acknowledgements.
pub fn default_retention_notices() -> Vec<RetentionNotice> {
    vec![
        RetentionNotice {
            category: "tax_and_invoices".to_owned(),
            legal_basis: "GoBD / § 147 AO / § 257 HGB".to_owned(),
            retention_years: 10,
            description_de: "Buchungsbelege, Rechnungen und steuerrelevante Unterlagen unterliegen nach GoBD, § 147 AO und § 257 HGB einer gesetzlichen Aufbewahrungsfrist von 10 Jahren und werden bis zum Ablauf gesperrt statt gelöscht.".to_owned(),
            description_en: "Invoices, accounting vouchers, and tax-relevant records are subject to a 10-year statutory retention period under German GoBD, § 147 AO, and § 257 HGB and are restricted rather than erased until expiry.".to_owned(),
        },
        RetentionNotice {
            category: "business_correspondence".to_owned(),
            legal_basis: "§ 257 HGB / § 147 AO".to_owned(),
            retention_years: 6,
            description_de: "Empfangene und abgesandte Handelsbriefe sowie geschäftsrelevante Korrespondenz unterliegen nach § 257 HGB und § 147 AO einer Aufbewahrungsfrist von 6 Jahren.".to_owned(),
            description_en: "Received and sent business correspondence is subject to a 6-year statutory retention period under German § 257 HGB and § 147 AO.".to_owned(),
        },
        RetentionNotice {
            category: "legal_obligation_exception".to_owned(),
            legal_basis: "GDPR Art. 17(3)(b)".to_owned(),
            retention_years: 10,
            description_de: "Das Recht auf Löschung findet gemäß Art. 17 Abs. 3 lit. b DSGVO keine Anwendung, soweit die Verarbeitung zur Erfüllung einer rechtlichen Verpflichtung erforderlich ist; betroffene Datensätze werden stattdessen in ihrer Verarbeitung eingeschränkt.".to_owned(),
            description_en: "Under GDPR Art. 17(3)(b), the right to erasure does not apply where processing is required to comply with a legal obligation; affected records are instead restricted from ordinary processing until retention expires.".to_owned(),
        },
    ]
}

/// Assemble a versioned [`GdprExportBundle`] with a canonical lowercase SHA-256 hex digest
/// covering schema version, metadata, sorted sections, and statutory retention notices.
pub fn build_gdpr_export_bundle(
    actor_id: &str,
    exported_at: &str,
    sections: BTreeMap<String, Value>,
) -> Result<GdprExportBundle, GdprError> {
    let validated_actor_id = validate_required_field(actor_id, "actor_id")?;
    let validated_exported_at = validate_required_field(exported_at, "exported_at")?;

    for key in sections.keys() {
        if key.trim().is_empty() || key.chars().any(char::is_control) {
            return Err(GdprError::InvalidSectionKey);
        }
    }

    let retention_notices = default_retention_notices();
    let payload = DigestPayload {
        schema_version: GDPR_EXPORT_SCHEMA,
        exported_at: &validated_exported_at,
        actor_id: &validated_actor_id,
        sections: &sections,
        retention_notices: &retention_notices,
    };
    let value = serde_json::to_value(&payload).map_err(|_| GdprError::SerializationFailed)?;
    let sha256 = canonical_digest(&value);

    Ok(GdprExportBundle {
        schema_version: GDPR_EXPORT_SCHEMA.to_owned(),
        exported_at: validated_exported_at,
        actor_id: validated_actor_id,
        sha256,
        sections,
        retention_notices,
    })
}

/// Validate a user-submitted GDPR account deletion request, requiring an exact localized
/// confirmation phrase and acknowledgement of statutory retention obligations.
pub fn validate_gdpr_deletion_request(
    input: &GdprDeletionRequestInput,
) -> Result<ValidatedGdprDeletionRequest, GdprError> {
    let phrase = input.confirmation_phrase.trim();
    if phrase != CONFIRMATION_PHRASE_DE && phrase != CONFIRMATION_PHRASE_EN {
        return Err(GdprError::InvalidConfirmationPhrase);
    }
    if !input.acknowledge_legal_retention {
        return Err(GdprError::RetentionNotAcknowledged);
    }
    let reason = validate_optional_reason(input.reason.as_deref())?;

    Ok(ValidatedGdprDeletionRequest {
        actor_confirmation: phrase.to_owned(),
        reason,
        retention_notices: default_retention_notices(),
    })
}

fn validate_required_field(raw: &str, field: &'static str) -> Result<String, GdprError> {
    if raw.chars().any(char::is_control) {
        return Err(GdprError::InvalidControlChar(field));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GdprError::EmptyField(field));
    }
    Ok(trimmed.to_owned())
}

fn validate_optional_reason(reason: Option<&str>) -> Result<String, GdprError> {
    let Some(raw) = reason else {
        return Ok(String::new());
    };
    if raw.chars().any(|ch| ch.is_control() && ch != '\n') {
        return Err(GdprError::InvalidReason);
    }
    let trimmed = raw.trim();
    let len = trimmed.chars().count();
    if len > MAX_REASON_CHARS {
        return Err(GdprError::ReasonTooLong {
            len,
            max: MAX_REASON_CHARS,
        });
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::hex::is_lower_hex;

    #[test]
    fn default_retention_notices_cover_gobd_hgb_and_gdpr_art_17() {
        let notices = default_retention_notices();
        assert_eq!(notices.len(), 3);

        let tax = &notices[0];
        assert_eq!(tax.category, "tax_and_invoices");
        assert!(tax.legal_basis.contains("GoBD"));
        assert!(tax.legal_basis.contains("§ 147 AO"));
        assert!(tax.legal_basis.contains("§ 257 HGB"));
        assert_eq!(tax.retention_years, 10);
        assert!(!tax.description_de.is_empty());
        assert!(!tax.description_en.is_empty());

        let correspondence = &notices[1];
        assert_eq!(correspondence.category, "business_correspondence");
        assert!(correspondence.legal_basis.contains("§ 257 HGB"));
        assert_eq!(correspondence.retention_years, 6);
        assert!(!correspondence.description_de.is_empty());
        assert!(!correspondence.description_en.is_empty());

        let gdpr = &notices[2];
        assert_eq!(gdpr.category, "legal_obligation_exception");
        assert!(gdpr.legal_basis.contains("17(3)(b)"));
        assert!(!gdpr.description_de.is_empty());
        assert!(!gdpr.description_en.is_empty());
    }

    #[test]
    fn export_bundle_uses_deterministic_canonical_sha256_digest()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut first_sections = BTreeMap::new();
        first_sections.insert(
            "profile".to_owned(),
            json!({"name": "Jürgen Müller", "locale": "de"}),
        );
        first_sections.insert("bookings".to_owned(), json!([{"id": "b-1", "count": 2}]));

        let mut second_sections = BTreeMap::new();
        second_sections.insert("bookings".to_owned(), json!([{"count": 2, "id": "b-1"}]));
        second_sections.insert(
            "profile".to_owned(),
            json!({"locale": "de", "name": "Jürgen Müller"}),
        );

        let first =
            build_gdpr_export_bundle("  usr-42  ", " 2026-12-26T00:00:00Z ", first_sections)?;
        let second = build_gdpr_export_bundle("usr-42", "2026-12-26T00:00:00Z", second_sections)?;

        assert_eq!(first.schema_version, GDPR_EXPORT_SCHEMA);
        assert_eq!(first.actor_id, "usr-42");
        assert_eq!(first.exported_at, "2026-12-26T00:00:00Z");
        assert!(is_lower_hex(&first.sha256, 64));
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.retention_notices, default_retention_notices());

        let mut changed_sections = BTreeMap::new();
        changed_sections.insert(
            "profile".to_owned(),
            json!({"name": "Jürgen Müller", "locale": "en"}),
        );
        changed_sections.insert("bookings".to_owned(), json!([{"id": "b-1", "count": 2}]));
        let changed = build_gdpr_export_bundle("usr-42", "2026-12-26T00:00:00Z", changed_sections)?;
        assert_ne!(first.sha256, changed.sha256);

        let other_actor =
            build_gdpr_export_bundle("usr-99", "2026-12-26T00:00:00Z", BTreeMap::new())?;
        let base_empty =
            build_gdpr_export_bundle("usr-42", "2026-12-26T00:00:00Z", BTreeMap::new())?;
        assert_ne!(other_actor.sha256, base_empty.sha256);
        Ok(())
    }

    #[test]
    fn export_bundle_rejects_empty_or_control_char_fields() {
        assert_eq!(
            build_gdpr_export_bundle("", "2026-12-26T00:00:00Z", BTreeMap::new()),
            Err(GdprError::EmptyField("actor_id"))
        );
        assert_eq!(
            build_gdpr_export_bundle("usr-1", "   ", BTreeMap::new()),
            Err(GdprError::EmptyField("exported_at"))
        );
        assert_eq!(
            build_gdpr_export_bundle("usr-1\n", "2026-12-26T00:00:00Z", BTreeMap::new()),
            Err(GdprError::InvalidControlChar("actor_id"))
        );

        let mut bad_sections = BTreeMap::new();
        bad_sections.insert("bad\tkey".to_owned(), json!({}));
        assert_eq!(
            build_gdpr_export_bundle("usr-1", "2026-12-26T00:00:00Z", bad_sections),
            Err(GdprError::InvalidSectionKey)
        );
    }

    #[test]
    fn validates_gdpr_deletion_phrases_acknowledgement_and_reason() -> Result<(), GdprError> {
        let de_ok = validate_gdpr_deletion_request(&GdprDeletionRequestInput {
            confirmation_phrase: "  KONTO LÖSCHEN  ".to_owned(),
            reason: Some("  Ich nutze das Konto nicht mehr.\nVielen Dank.  ".to_owned()),
            acknowledge_legal_retention: true,
        })?;
        assert_eq!(de_ok.actor_confirmation, "KONTO LÖSCHEN");
        assert_eq!(
            de_ok.reason,
            "Ich nutze das Konto nicht mehr.\nVielen Dank."
        );
        assert_eq!(de_ok.retention_notices, default_retention_notices());

        let en_ok = validate_gdpr_deletion_request(&GdprDeletionRequestInput {
            confirmation_phrase: "DELETE ACCOUNT".to_owned(),
            reason: None,
            acknowledge_legal_retention: true,
        })?;
        assert_eq!(en_ok.actor_confirmation, "DELETE ACCOUNT");
        assert!(en_ok.reason.is_empty());

        let max_reason = "a".repeat(MAX_REASON_CHARS);
        let max_ok = validate_gdpr_deletion_request(&GdprDeletionRequestInput {
            confirmation_phrase: "DELETE ACCOUNT".to_owned(),
            reason: Some(max_reason.clone()),
            acknowledge_legal_retention: true,
        })?;
        assert_eq!(max_ok.reason, max_reason);

        for bad_phrase in ["", "delete account", "konto löschen", "DELETE  ACCOUNT"] {
            assert_eq!(
                validate_gdpr_deletion_request(&GdprDeletionRequestInput {
                    confirmation_phrase: bad_phrase.to_owned(),
                    reason: None,
                    acknowledge_legal_retention: true,
                }),
                Err(GdprError::InvalidConfirmationPhrase)
            );
        }

        assert_eq!(
            validate_gdpr_deletion_request(&GdprDeletionRequestInput {
                confirmation_phrase: "DELETE ACCOUNT".to_owned(),
                reason: None,
                acknowledge_legal_retention: false,
            }),
            Err(GdprError::RetentionNotAcknowledged)
        );

        let too_long_reason = "a".repeat(MAX_REASON_CHARS + 1);
        assert_eq!(
            validate_gdpr_deletion_request(&GdprDeletionRequestInput {
                confirmation_phrase: "DELETE ACCOUNT".to_owned(),
                reason: Some(too_long_reason),
                acknowledge_legal_retention: true,
            }),
            Err(GdprError::ReasonTooLong {
                len: MAX_REASON_CHARS + 1,
                max: MAX_REASON_CHARS,
            })
        );

        for bad_reason in ["bad\rline", "bad\ttab", "bad\0nul"] {
            assert_eq!(
                validate_gdpr_deletion_request(&GdprDeletionRequestInput {
                    confirmation_phrase: "DELETE ACCOUNT".to_owned(),
                    reason: Some(bad_reason.to_owned()),
                    acknowledge_legal_retention: true,
                }),
                Err(GdprError::InvalidReason)
            );
        }
        Ok(())
    }
}
