//! Full managed profile reads and updates for authorized admin/management staff.
use super::{BAD, DENIED, Person, Result, dao, parse_uuid_bytes};
use crate::invoice_repository::period;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveManagedProfileDetailsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_user_id: String,
    p_payload: Payload,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ManagedProfileDetailsPayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Payload {
    display_name: String,
    bio_de: Option<String>,
    bio_en: Option<String>,
    phone: Option<String>,
    time_zone: String,
    locale: String,
    country: Option<String>,
    teaching_experience: Option<String>,
    #[serde(default)]
    languages: Vec<String>,
    #[serde(default)]
    labels: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Normalized {
    display_name: String,
    bio_de: Option<String>,
    bio_en: Option<String>,
    phone: Option<String>,
    time_zone: String,
    locale: String,
    country: String,
    teaching_experience: String,
    languages: Vec<String>,
    labels: Vec<String>,
}

struct Snapshot {
    id: String,
    fields: Normalized,
}

fn validate_user_id(raw: &str) -> Result<String> {
    parse_uuid_bytes(raw).map_err(|_| BAD)?;
    Ok(raw.to_ascii_lowercase())
}

fn normalize_tags(values: Vec<String>, limit: usize, width: usize) -> Result<Vec<String>> {
    if values.len() > limit {
        return Err(BAD);
    }
    let mut entries = BTreeMap::new();
    for raw in values {
        let s = raw.trim_matches(' ');
        if !(1..=width).contains(&s.chars().count()) || s.chars().any(char::is_control) {
            return Err(BAD);
        }
        let key = s.to_lowercase();
        let entry = entries.entry(key).or_insert_with(|| s.to_owned());
        if s < entry.as_str() {
            *entry = s.to_owned();
        }
    }
    Ok(entries.into_values().collect())
}

fn normalize_optional_single_line(value: Option<String>, max_len: usize) -> Result<Option<String>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    if raw.chars().count() > max_len || raw.chars().any(char::is_control) {
        return Err(BAD);
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

fn normalize_optional_multiline(value: Option<String>, max_len: usize) -> Result<Option<String>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    if raw.chars().count() > max_len || raw.contains('\0') {
        return Err(BAD);
    }
    if raw.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(raw))
    }
}

fn normalize_experience(value: Option<String>) -> Result<String> {
    let Some(raw) = value else {
        return Ok(String::new());
    };
    if raw.chars().count() > 4000 || raw.contains('\0') {
        return Err(BAD);
    }
    Ok(raw)
}

fn validate_payload(p: Payload) -> Result<Normalized> {
    let display_name = p.display_name.trim();
    if !(1..=120).contains(&display_name.chars().count())
        || display_name.chars().any(char::is_control)
        || !matches!(p.locale.as_str(), "de" | "en")
        || !period::known_zone(&p.time_zone)
    {
        return Err(BAD);
    }
    Ok(Normalized {
        display_name: display_name.to_owned(),
        bio_de: normalize_optional_multiline(p.bio_de, 4000)?,
        bio_en: normalize_optional_multiline(p.bio_en, 4000)?,
        phone: normalize_optional_single_line(p.phone, 50)?,
        time_zone: p.time_zone,
        locale: p.locale,
        country: normalize_optional_single_line(p.country, 100)?.unwrap_or_default(),
        teaching_experience: normalize_experience(p.teaching_experience)?,
        languages: normalize_tags(p.languages, 15, 50)?,
        labels: normalize_tags(p.labels, 20, 40)?,
    })
}

fn changed_fields(before: &Normalized, after: &Normalized) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if before.display_name != after.display_name {
        fields.push("display_name");
    }
    if before.bio_de != after.bio_de {
        fields.push("bio_de");
    }
    if before.bio_en != after.bio_en {
        fields.push("bio_en");
    }
    if before.phone != after.phone {
        fields.push("phone");
    }
    if before.time_zone != after.time_zone {
        fields.push("time_zone");
    }
    if before.locale != after.locale {
        fields.push("locale");
    }
    if before.country != after.country {
        fields.push("country");
    }
    if before.teaching_experience != after.teaching_experience {
        fields.push("teaching_experience");
    }
    if before.languages != after.languages {
        fields.push("languages");
    }
    if before.labels != after.labels {
        fields.push("labels");
    }
    fields
}

fn decode_target(row: &PgRow) -> Result<Snapshot> {
    Ok(Snapshot {
        id: row.try_get("id")?,
        fields: Normalized {
            display_name: row
                .try_get::<Option<String>, _>("display_name")?
                .unwrap_or_default(),
            bio_de: row.try_get("bio_de")?,
            bio_en: row.try_get("bio_en")?,
            phone: row.try_get("phone")?,
            time_zone: row.try_get("time_zone")?,
            locale: row.try_get("locale")?,
            country: row
                .try_get::<Option<String>, _>("country")?
                .unwrap_or_default(),
            teaching_experience: row
                .try_get::<Option<String>, _>("teaching_experience")?
                .unwrap_or_default(),
            languages: row
                .try_get::<Option<Vec<String>>, _>("languages")?
                .unwrap_or_default(),
            labels: row
                .try_get::<Option<Vec<String>>, _>("labels")?
                .unwrap_or_default(),
        },
    })
}

fn target_json(user_id: &str, fields: &Normalized) -> Value {
    json!({
        "id": user_id,
        "display_name": fields.display_name,
        "bio_de": fields.bio_de,
        "bio_en": fields.bio_en,
        "phone": fields.phone,
        "time_zone": fields.time_zone,
        "locale": fields.locale,
        "country": fields.country,
        "teaching_experience": fields.teaching_experience,
        "languages": fields.languages,
        "labels": fields.labels,
    })
}

pub(super) async fn read(db: &mut PgConnection, q: Person) -> Result<Value> {
    let user_id = validate_user_id(&q.p_user_id)?;
    local_context!(&mut *db, "profile_user" => &user_id).await?;
    let row = dao::managed_target(db, &user_id).await?.ok_or(DENIED)?;
    let snapshot = decode_target(&row)?;
    Ok(target_json(&snapshot.id, &snapshot.fields))
}

pub(super) async fn save(db: &mut PgConnection, q: Save) -> Result<Value> {
    let user_id = validate_user_id(&q.p_user_id)?;
    let validated = validate_payload(q.p_payload)?;
    local_context!(&mut *db, "profile_user" => &user_id).await?;
    let existing = dao::managed_target(&mut *db, &user_id)
        .await?
        .ok_or(DENIED)?;
    let prior = decode_target(&existing)?;
    let changed = changed_fields(&prior.fields, &validated);
    period::arm_stored_zone(&mut *db, &validated.time_zone).await?;
    dao::save_managed_account(
        &mut *db,
        &user_id,
        dao::ManagedAccount {
            display_name: &validated.display_name,
            bio_de: validated.bio_de.clone(),
            bio_en: validated.bio_en.clone(),
            phone: validated.phone.clone(),
            time_zone: &validated.time_zone,
            locale: &validated.locale,
        },
    )
    .await?;
    dao::upsert_managed_details(
        &mut *db,
        &user_id,
        dao::Details {
            country: &validated.country,
            languages: validated.languages.clone(),
            experience: validated.teaching_experience.clone(),
            labels: validated.labels.clone(),
        },
    )
    .await?;
    let audit_details = json!({ "fields": changed }).to_string();
    dao::insert_managed_audit(&mut *db, &user_id, &audit_details).await?;
    Ok(target_json(&user_id, &validated))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_payload() -> Payload {
        Payload {
            display_name: "  Alex Example  ".to_owned(),
            bio_de: Some("Erste Zeile\nZweite Zeile".to_owned()),
            bio_en: Some("   ".to_owned()),
            phone: Some("  +49 30 12345  ".to_owned()),
            time_zone: "Europe/Berlin".to_owned(),
            locale: "de".to_owned(),
            country: Some("  DE  ".to_owned()),
            teaching_experience: Some("10 Jahre".to_owned()),
            languages: vec![
                "deutsch".to_owned(),
                " Deutsch ".to_owned(),
                "EN".to_owned(),
            ],
            labels: vec!["senior".to_owned(), "Senior".to_owned(), "B2B".to_owned()],
        }
    }

    #[test]
    fn validates_full_payload_and_normalizes_fields() {
        let normalized = validate_payload(valid_payload()).unwrap();
        assert_eq!(normalized.display_name, "Alex Example");
        assert_eq!(
            normalized.bio_de.as_deref(),
            Some("Erste Zeile\nZweite Zeile")
        );
        assert_eq!(normalized.bio_en, None);
        assert_eq!(normalized.phone.as_deref(), Some("+49 30 12345"));
        assert_eq!(normalized.country, "DE");
        assert_eq!(normalized.teaching_experience, "10 Jahre");
        assert_eq!(normalized.languages, vec!["Deutsch", "EN"]);
        assert_eq!(normalized.labels, vec!["B2B", "Senior"]);
    }

    #[test]
    fn rejects_invalid_display_name_locale_and_time_zone() {
        let mut p = valid_payload();
        p.display_name = "   ".to_owned();
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.display_name = "a".repeat(121);
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.display_name = "Alex\nExample".to_owned();
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.locale = "fr".to_owned();
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.time_zone = "Invalid/Zone".to_owned();
        assert!(matches!(validate_payload(p), Err(BAD)));
    }

    #[test]
    fn rejects_overlong_and_control_character_fields() {
        let mut p = valid_payload();
        p.bio_de = Some("x".repeat(4001));
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.bio_en = Some("ok\0bad".to_owned());
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.phone = Some("1".repeat(51));
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.phone = Some("123\t456".to_owned());
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.country = Some("c".repeat(101));
        assert!(matches!(validate_payload(p), Err(BAD)));

        let mut p = valid_payload();
        p.teaching_experience = Some("e".repeat(4001));
        assert!(matches!(validate_payload(p), Err(BAD)));
    }

    #[test]
    fn normalizes_and_deduplicates_languages_and_labels() {
        assert_eq!(
            normalize_tags(
                vec![" en ".to_owned(), "EN".to_owned(), "de".to_owned()],
                15,
                50
            )
            .unwrap(),
            vec!["de", "EN"]
        );
        assert!(matches!(
            normalize_tags(vec![" ".to_owned()], 15, 50),
            Err(BAD)
        ));
        assert!(matches!(
            normalize_tags(vec!["a\nb".to_owned()], 15, 50),
            Err(BAD)
        ));
        assert!(matches!(
            normalize_tags(vec!["x".repeat(51)], 15, 50),
            Err(BAD)
        ));
        assert!(matches!(
            normalize_tags((0..16).map(|i| format!("lang-{i}")).collect(), 15, 50),
            Err(BAD)
        ));
        assert!(matches!(
            normalize_tags(vec!["x".repeat(41)], 20, 40),
            Err(BAD)
        ));
        assert!(matches!(
            normalize_tags((0..21).map(|i| format!("lbl-{i}")).collect(), 20, 40),
            Err(BAD)
        ));
    }

    #[test]
    fn changed_fields_lists_only_modified_names_without_values() {
        let before = validate_payload(valid_payload()).unwrap();
        let mut after_payload = valid_payload();
        after_payload.phone = Some("+49 40 99999".to_owned());
        after_payload.labels.push("Coaching".to_owned());
        let after = validate_payload(after_payload).unwrap();
        assert_eq!(changed_fields(&before, &after), vec!["phone", "labels"]);
        assert!(changed_fields(&before, &before).is_empty());
    }
}
