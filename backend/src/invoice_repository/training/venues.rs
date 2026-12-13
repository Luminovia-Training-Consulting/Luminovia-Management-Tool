//! Course venue directory and revision-protected edits. Venue snapshots are
//! copied at selection time so editing the directory leaves agreements intact.
use super::{
    BTreeMap, Deserialize, LIMIT, PgConnection, ReadError, Row, TimeZone, Value, bounded, json,
    parse_uuid_bytes, stamp, utc,
};
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Save {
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
#[serde(deny_unknown_fields)]
struct Venue {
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
async fn company(db: &mut PgConnection, id: &str) -> Result<()> {
    parse_uuid_bytes(id).map_err(|_| BAD)?;
    sqlx::query("select id from private.work_clients where id=$1::text::uuid")
        .bind(id)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    Ok(())
}
pub(in crate::invoice_repository) async fn locations(
    db: &mut PgConnection,
    id: &str,
) -> Result<Vec<Value>> {
    company(db, id).await?;
    let rows=bounded(sqlx::query("select id::text,revision,details::text,is_default,archived_at::text from private.work_venues
        where organisation_id=$1::text::uuid order by archived_at nulls first,details->>'name',details->>'room',id limit $2")
        .bind(id).bind(LIMIT).fetch_all(db).await?)?;
    let mut list = Vec::with_capacity(rows.len());
    for r in rows {
        let archived = r
            .try_get::<Option<&str>, _>("archived_at")?
            .map(stamp)
            .transpose()?
            .map(utc);
        let details = super::readiness::delivery::parse(r.try_get("details")?)?;
        list.push(json!({"id":r.try_get::<&str,_>("id")?,"revision":r.try_get::<i32,_>("revision")?,
            "details":details,"is_default":r.try_get::<bool,_>("is_default")?,"archived_at":archived}));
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
    let rows=bounded(sqlx::query("select id::text,revision,archived_at::text from private.write_delivery_location
        where organisation_id=$1::text::uuid and (id=$2::text::uuid or ($3 and is_default)) order by id limit $4 for update")
        .bind(&id).bind(selected).bind(venue.is_default).bind(LIMIT).fetch_all(&mut *db).await?)?;
    for row in rows {
        let key: &str = row.try_get("id")?;
        let revision: i32 = row.try_get("revision")?;
        if selected.is_some_and(|s| s.eq_ignore_ascii_case(key)) {
            found = true;
            if revision != expected {
                return Err(ReadError::Conflict);
            }
            archive = row.try_get::<Option<String>, _>("archived_at")?;
        } else {
            sqlx::query("update private.write_delivery_location set is_default=false,revision=$1,updated_at=$2::text::timestamptz where id=$3::text::uuid")
                .bind(revision.checked_add(1).ok_or(BAD)?).bind(&now).bind(key).execute(&mut *db).await?;
        }
    }
    let details = serde_json::to_string(&venue.details).map_err(|_| BAD)?;
    let saved: String = if let Some(key) = selected {
        if !found {
            return Err(ReadError::Denied);
        }
        let archived = venue.archived.then(|| archive.as_deref().unwrap_or(&now));
        sqlx::query_scalar("update private.write_delivery_location set details=$1::text::jsonb,is_default=$2,archived_at=$3::text::timestamptz,
            revision=$4,updated_at=$5::text::timestamptz where id=$6::text::uuid and revision=$7 returning id::text")
            .bind(details).bind(venue.is_default).bind(archived).bind(expected.checked_add(1).ok_or(BAD)?)
            .bind(&now).bind(key).bind(expected).fetch_optional(db).await?.ok_or(ReadError::Conflict)?
    } else {
        sqlx::query_scalar(
            "insert into private.write_delivery_location(organisation_id,details,is_default)
            values($1::text::uuid,$2::text::jsonb,$3) returning id::text",
        )
        .bind(&id)
        .bind(details)
        .bind(venue.is_default)
        .fetch_one(db)
        .await?
    };
    Ok(json!(saved))
}
