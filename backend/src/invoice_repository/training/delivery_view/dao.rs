//! Database queries used by the delivery read view.
use sqlx::{PgConnection, postgres::PgRow};

pub(super) type OfferRow = (String, Option<String>);
pub(super) type SlotRow = (String, String, String, bool, Option<String>);

pub(super) async fn offer_sessions(
    db: &mut PgConnection,
    ids: &[String],
    limit: i64,
) -> Result<Vec<OfferRow>, sqlx::Error> {
    sqlx::query_as("select o.id::text,a.sessions::text from private.delivery_offers o left join private.delivery_agreements a on a.id=o.id where o.id=any($1::text[]::uuid[]) limit $2")
        .bind(ids).bind(limit).fetch_all(&mut *db).await
}

pub(super) async fn fallback_places(
    db: &mut PgConnection,
    ids: &[String],
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    sqlx::query("select mode,city,country,overrides_enabled,slot_mode,has_venue,slot_city,slot_country,id::text from private.delivery_places where id=any($1::text[]::uuid[]) and not exists(select from private.delivery_agreements a where a.id=delivery_places.id) limit $2")
        .bind(ids).bind(limit).fetch_all(&mut *db).await
}

pub(super) async fn run(db: &mut PgConnection, id: &str) -> Result<Option<PgRow>, sqlx::Error> {
    sqlx::query("select organisation_id::text,delivery_type,manager,learner,revision,defaults::text,overrides_enabled,company_platform,offered,enrolled,published from private.delivery_runs where id=$1::text::uuid")
        .bind(id).fetch_optional(&mut *db).await
}

pub(super) async fn slots(
    db: &mut PgConnection,
    id: &str,
    limit: i64,
) -> Result<Vec<SlotRow>, sqlx::Error> {
    sqlx::query_as("select id::text,starts_at::text,ends_at::text,instructor,config::text from private.delivery_slots s where run_id=$1::text::uuid order by s.starts_at,s.id limit $2")
        .bind(id).bind(limit).fetch_all(&mut *db).await
}
