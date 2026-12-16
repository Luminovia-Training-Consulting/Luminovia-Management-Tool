//! Calendar checks use the same transaction-scoped actor lock as claims.
//! Do not reuse the calendar snapshot outside that transaction.
use super::*;

#[derive(Default)]
pub(super) struct Validation {
    busy: Option<Busy>,
}
struct Busy {
    confirmed_only: bool,
    start: Timestamp,
    end: Timestamp,
    // Prefix maxima make even overlapping historical records searchable.
    spans: Vec<(Timestamp, Timestamp)>,
}

pub(super) fn check_zone(name: &str) -> Result<()> {
    if !crate::invoice_repository::period::known_zone(name) {
        return Err(BAD);
    }
    Ok(())
}

pub(super) async fn profile(db: &mut PgConnection) -> Result<()> {
    sqlx::query(crate::calendar_effects_sql::PROFILE)
        .fetch_optional(db)
        .await?
        .ok_or(ReadError::Denied)?;
    Ok(())
}

pub(super) async fn actor_mutex(db: &mut PgConnection) -> Result<()> {
    crate::invoice_repository::context_dao::Lock::actor("", "")
        .acquire(db)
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
        let rows = dao::busy_periods(db, confirmed_only, utc(start), utc(end)).await?;
        if rows.len() > 50000 {
            return Ok(());
        } // Fall back to an indexed probe for each span.
        let mut rows = rows
            .into_iter()
            .map(|(a, b)| {
                Ok((
                    super::super::period::stamp(&a)?,
                    super::super::period::stamp(&b)?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        rows.sort_unstable_by_key(|(start, end)| (*start, *end));
        let mut spans = Vec::with_capacity(rows.len());
        let mut until = start;
        for (a, b) in rows {
            until = until.max(b);
            spans.push((a, until));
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
            dao::has_conflict(db, confirmed_only, utc(start), utc(end)).await?
        };
        if conflict { Err(STALE) } else { Ok(()) }
    }
}
