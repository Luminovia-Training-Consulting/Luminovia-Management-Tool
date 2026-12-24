//! Course venue directory and revision-protected edits. Venue snapshots are
//! copied at selection time so editing the directory leaves agreements intact.
use super::venues_dao as dao;
use super::{
    BTreeMap, Deserialize, LIMIT, PgConnection, ReadError, TimeZone, Value, bounded, json,
    parse_uuid_bytes, stamp, utc,
};
pub(super) type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveTrainingVenueInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_organisation_id: String,
    #[serde(deserialize_with = "nullable_id")]
    p_venue_id: Option<String>,
    p_expected_revision: i32,
    p_payload: Venue,
}
fn nullable_id<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TrainingVenuePayload"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Venue {
    details: BTreeMap<String, String>,
    is_default: bool,
    archived: bool,
}
impl Venue {
    fn validate(&self) -> Result<()> {
        if self.archived && self.is_default {
            return Err(BAD);
        }
        for (key, value) in &self.details {
            if !matches!(
                key.as_str(),
                "name"
                    | "street"
                    | "house_number"
                    | "address_line"
                    | "postal_code"
                    | "city"
                    | "region"
                    | "country"
                    | "building"
                    | "floor"
                    | "room"
                    | "time_zone"
                    | "contact_name"
                    | "contact_phone"
                    | "contact_email"
                    | "reception"
                    | "access"
                    | "parking"
                    | "transport"
                    | "accessibility"
                    | "equipment"
                    | "notes"
            ) || value.chars().count() > 1000
                || value.contains('\0')
            {
                return Err(BAD);
            }
        }
        for (key, max) in [("name", 160), ("country", 100), ("city", 160)] {
            if !(1..=max).contains(&self.details.get(key).ok_or(BAD)?.trim().chars().count()) {
                return Err(BAD);
            }
        }
        TimeZone::get(self.details.get("time_zone").ok_or(BAD)?).map_err(|_| BAD)?;
        Ok(())
    }
}
pub(in crate::invoice_repository) async fn company(db: &mut PgConnection, id: &str) -> Result<()> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    dao::company_exists(db, id).await?;
    Ok(())
}
pub(in crate::invoice_repository) async fn directory_rows(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<dao::LocationRow>> {
    dao::locations(db, id, dao::Listing::Directory).await
}
pub(in crate::invoice_repository) async fn locations(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<Value>> {
    company(db, id).await?;
    let rows = bounded(dao::locations(db, id, dao::Listing::Training(LIMIT)).await?)?;
    let mut list = Vec::with_capacity(rows.len());
    for (id, revision, details, is_default, archived) in rows {
        let archived = archived.as_deref().map(stamp).transpose()?.map(utc);
        let details = super::readiness::delivery::parse(&details)?;
        list.push(json!({"id":id,"revision":revision,"details":details,
            "is_default":is_default,"archived_at":archived}));
    }
    Ok(list)
}
pub(super) async fn save(db: &mut PgConnection, req: Save) -> Result<Value> {
    let id = req.p_organisation_id;
    let selected = req.p_venue_id.as_deref();
    if let Some(key) = selected {
        parse_uuid_bytes(key).map_err(|_| BAD)?;
    }
    let venue = req.p_payload;
    venue.validate()?;
    company(db, &id).await?;
    let expected = req.p_expected_revision;
    if expected < 0 || selected.is_none() && (expected != 0 || venue.archived) {
        return Err(BAD);
    }
    let now = utc(super::Timestamp::now());
    let mut archive = None;
    let mut found = false;
    let rows = bounded(dao::lock_save_targets(db, &id, selected, venue.is_default, LIMIT).await?)?;
    for (key, revision, archived) in rows {
        if selected.is_some_and(|s| s.eq_ignore_ascii_case(&key)) {
            found = true;
            if revision != expected {
                return Err(ReadError::Conflict);
            }
            archive = archived;
        } else {
            dao::unset_default(db, &key, revision.checked_add(1).ok_or(BAD)?, &now).await?;
        }
    }
    let details = serde_json::to_string(&venue.details).map_err(|_| BAD)?;
    let saved: String = if let Some(key) = selected {
        if !found {
            return Err(ReadError::Denied);
        }
        let archived = venue.archived.then(|| archive.as_deref().unwrap_or(&now));
        dao::update(
            db,
            dao::VenueUpdate {
                id: key,
                details: &details,
                is_default: venue.is_default,
                archived_at: archived,
                revision: expected.checked_add(1).ok_or(BAD)?,
                updated_at: &now,
                expected,
            },
        )
        .await?
        .ok_or(ReadError::Conflict)?
    } else {
        dao::insert(db, &id, &details, venue.is_default).await?
    };
    Ok(json!(saved))
}
