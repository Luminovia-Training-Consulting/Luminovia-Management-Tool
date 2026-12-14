//! Calendar checks use the same transaction-scoped actor lock as claims.
//! Do not reuse the calendar snapshot outside that transaction.
use super::*;
use jiff::tz::TimeZone;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Validation {
    zones: Option<BTreeSet<String>>,
    busy: Option<Busy>,
}
struct Busy {
    confirmed_only: bool,
    start: Timestamp,
    end: Timestamp,
    // Prefix maxima make even overlapping historical records searchable.
    spans: Vec<(Timestamp, Timestamp)>,
}

impl Validation {
    // Jiff resolves names case-insensitively. A persisted name must also
    // exist verbatim in the server's zone database. Read its inventory at
    // most once per command, even for an import or a mixed calendar batch.
    pub(super) async fn check(&mut self, db: &mut PgConnection, name: &str) -> Result<()> {
        if name.len() > 100 || TimeZone::get(name).is_err() {
            return Err(BAD);
        }
        if self.zones.is_none() {
            let names =
                sqlx::query_scalar::<_, String>("select name from pg_catalog.pg_timezone_names")
                    .fetch_all(db)
                    .await?;
            self.zones = Some(names.into_iter().collect());
        }
        if !self
            .zones
            .as_ref()
            .is_some_and(|names| names.contains(name))
        {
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

impl Validation {
    // All operations in a package have the same scope. No mutation in that
    // package can change a claim or release an assignment session.
    pub(super) async fn preload(
        &mut self,
        db: &mut PgConnection,
        confirmed_only: bool,
        start: Timestamp,
        end: Timestamp,
    ) -> Result<()> {
        let query = if confirmed_only {
            "select starts_at::text,ends_at::text from private.calendar_confirmed c
           where c.starts_at<$2::text::timestamptz and c.ends_at>$1::text::timestamptz order by c.starts_at limit 50001"
        } else {
            "select starts_at::text,ends_at::text from private.planner_reserved r
           where r.starts_at<$2::text::timestamptz and r.ends_at>$1::text::timestamptz order by r.starts_at limit 50001"
        };
        let rows = sqlx::query_as::<_, (String, String)>(query)
            .bind(utc(start))
            .bind(utc(end))
            .fetch_all(db)
            .await?;
        if rows.len() > 50000 {
            return Ok(());
        } // Fall back to an indexed probe for each span.
        let mut spans = Vec::with_capacity(rows.len());
        let mut until = start;
        for (a, b) in rows {
            until = until.max(super::super::period::stamp(&b)?);
            spans.push((super::super::period::stamp(&a)?, until));
        }
        self.busy = Some(Busy {
            confirmed_only,
            start,
            end,
            spans,
        });
        Ok(())
    }

    pub(super) async fn available(
        &self,
        db: &mut PgConnection,
        confirmed_only: bool,
        start: Timestamp,
        end: Timestamp,
    ) -> Result<()> {
        let conflict = if let Some(b) = self
            .busy
            .as_ref()
            .filter(|b| b.confirmed_only == confirmed_only && start >= b.start && end <= b.end)
        {
            let i = b.spans.partition_point(|(a, _)| *a < end);
            i > 0 && b.spans[i - 1].1 > start
        } else {
            let query = if confirmed_only {
                "select 1 from private.calendar_confirmed where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz limit 1"
            } else {
                "select 1 from private.planner_reserved where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz limit 1"
            };
            sqlx::query(query)
                .bind(utc(start))
                .bind(utc(end))
                .fetch_optional(db)
                .await?
                .is_some()
        };
        if conflict { Err(STALE) } else { Ok(()) }
    }
}
