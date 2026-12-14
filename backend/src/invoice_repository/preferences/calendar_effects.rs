//! Request-local validation. The database retains its independent owner,
//! assignment exclusion, interval and optimistic concurrency constraints.
use super::*;
use jiff::tz::TimeZone;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Zones(Option<BTreeSet<String>>);

impl Zones {
    // Jiff resolves names case-insensitively. A persisted name must also
    // exist verbatim in the server's zone database. Read its inventory at
    // most once per command, even for an import or a mixed calendar batch.
    pub(super) async fn check(&mut self, db: &mut PgConnection, name: &str) -> Result<()> {
        if name.len() > 100 || TimeZone::get(name).is_err() {
            return Err(BAD);
        }
        if self.0.is_none() {
            let names =
                sqlx::query_scalar::<_, String>("select name from pg_catalog.pg_timezone_names")
                    .fetch_all(db)
                    .await?;
            self.0 = Some(names.into_iter().collect());
        }
        if !self.0.as_ref().is_some_and(|names| names.contains(name)) {
            return Err(BAD);
        }
        Ok(())
    }
}

pub(super) async fn profile(db: &mut PgConnection) -> Result<()> {
    sqlx::query(crate::calendar_effects_sql::PROFILE)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    Ok(())
}

pub(super) async fn actor_mutex(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
        .execute(db)
        .await?;
    Ok(())
}

// The caller holds the profile SHARE lock and then the actor mutex. A
// half-open interval does not conflict with a booking ending at its start.
pub(super) async fn available(
    db: &mut PgConnection,
    start: Timestamp,
    end: Timestamp,
) -> Result<()> {
    if sqlx::query(
        "select 1 from private.calendar_confirmed
         where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz limit 1",
    )
    .bind(utc(start))
    .bind(utc(end))
    .fetch_optional(db)
    .await?
    .is_some()
    {
        return Err(STALE);
    }
    Ok(())
}
