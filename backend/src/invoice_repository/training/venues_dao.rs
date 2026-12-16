use sqlx::PgConnection;

use super::Result;

pub(super) async fn company_exists(db: &mut PgConnection, id: &str) -> Result<()> {
    let exists: bool = sqlx::query_scalar(
        "select exists(select from private.work_clients where id=$1::text::uuid)",
    )
    .bind(id)
    .fetch_one(db)
    .await?;
    if !exists {
        return Err(crate::invoice_repository::ReadError::Denied);
    }
    Ok(())
}

pub(super) type LocationRow = (String, i32, String, bool, Option<String>);
pub(super) type SaveTarget = (String, i32, Option<String>);

pub(super) async fn locations(
    db: &mut PgConnection,
    organisation_id: &str,
    limit: i64,
) -> Result<Vec<LocationRow>> {
    Ok(sqlx::query_as(
        "select id::text,revision,details::text,is_default,archived_at::text \
         from private.work_venues where organisation_id=$1::text::uuid \
         order by archived_at nulls first,details->>'name',details->>'room',id limit $2",
    )
    .bind(organisation_id)
    .bind(limit)
    .fetch_all(db)
    .await?)
}

pub(super) async fn lock_save_targets(
    db: &mut PgConnection,
    organisation_id: &str,
    venue_id: Option<&str>,
    default: bool,
    limit: i64,
) -> Result<Vec<SaveTarget>> {
    Ok(sqlx::query_as(
        "select id::text,revision,archived_at::text from private.write_delivery_location \
         where organisation_id=$1::text::uuid and (id=$2::text::uuid or ($3 and is_default)) \
         order by id limit $4 for update",
    )
    .bind(organisation_id)
    .bind(venue_id)
    .bind(default)
    .bind(limit)
    .fetch_all(db)
    .await?)
}

pub(super) async fn unset_default(
    db: &mut PgConnection,
    id: &str,
    revision: i32,
    updated_at: &str,
) -> Result<()> {
    sqlx::query(
        "update private.write_delivery_location set is_default=false,revision=$1,
         updated_at=$2::text::timestamptz where id=$3::text::uuid",
    )
    .bind(revision)
    .bind(updated_at)
    .bind(id)
    .execute(db)
    .await?;
    Ok(())
}

pub(super) struct VenueUpdate<'a> {
    pub(super) id: &'a str,
    pub(super) details: &'a str,
    pub(super) is_default: bool,
    pub(super) archived_at: Option<&'a str>,
    pub(super) revision: i32,
    pub(super) updated_at: &'a str,
    pub(super) expected: i32,
}

pub(super) async fn update(
    db: &mut PgConnection,
    venue: VenueUpdate<'_>,
) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "update private.write_delivery_location
         set details=$1::text::jsonb,is_default=$2,archived_at=$3::text::timestamptz,
             revision=$4,updated_at=$5::text::timestamptz
         where id=$6::text::uuid and revision=$7 returning id::text",
    )
    .bind(venue.details)
    .bind(venue.is_default)
    .bind(venue.archived_at)
    .bind(venue.revision)
    .bind(venue.updated_at)
    .bind(venue.id)
    .bind(venue.expected)
    .fetch_optional(db)
    .await?)
}

pub(super) async fn insert(
    db: &mut PgConnection,
    organisation_id: &str,
    details: &str,
    is_default: bool,
) -> Result<String> {
    Ok(sqlx::query_scalar(
        "insert into private.write_delivery_location(organisation_id,details,is_default)
         values($1::text::uuid,$2::text::jsonb,$3) returning id::text",
    )
    .bind(organisation_id)
    .bind(details)
    .bind(is_default)
    .fetch_one(db)
    .await?)
}
