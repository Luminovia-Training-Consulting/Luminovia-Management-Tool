//! A job price is booked once, even when its claims cross report windows
//! or lecturers. Amounts on individual ledger rows always take precedence.
use super::{ReadError, period::stamp};
use jiff::Timestamp;
use sqlx::{PgConnection, Row, postgres::PgRow};
use std::collections::{BTreeSet, HashMap, HashSet};

pub(super) const ANCHORS: &str = "select job_id::text,starts_at::text,claim_id::text from private.forecast_active_sessions where company_internal and job_id=any($1::text[]::uuid[])";
pub(super) const STARTS: &str = "select claim_id::text,starts_at::text from private.forecast_active_sessions where claim_id=any($1::text[]::uuid[])";

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Start(Timestamp, String);

#[derive(Default)]
pub(super) struct Anchors(HashMap<String, Start>);

// A join must never turn one confirmed obligation into multiple fees.
pub(super) fn validate_claims(rows: &[PgRow]) -> Result<(), ReadError> {
    let mut seen = HashSet::with_capacity(rows.len());
    for row in rows {
        if !seen.insert(row.try_get::<&str, _>("claim_id")?) {
            return Err(ReadError::Invalid);
        }
    }
    Ok(())
}

impl Anchors {
    fn observe(&mut self, row: &PgRow) -> Result<(), ReadError> {
        let job: &str = row.try_get("job_id")?;
        let candidate = Start(stamp(row.try_get("starts_at")?)?, row.try_get("claim_id")?);
        match self.0.get_mut(job) {
            Some(first) if candidate < *first => *first = candidate,
            Some(_) => (),
            None => {
                self.0.insert(job.to_owned(), candidate);
            }
        }
        Ok(())
    }

    pub(super) fn owns(&self, job: &str, claim: &str) -> Option<bool> {
        self.0.get(job).map(|first| first.1 == claim)
    }

    // Dated and lecturer-specific reports must also consider earlier claims
    // outside their filters. Fetch only start facts for the affected jobs.
    pub(super) async fn load<'a>(
        db: &mut PgConnection,
        claims: impl IntoIterator<Item = &'a PgRow>,
    ) -> Result<Self, ReadError> {
        let mut jobs = BTreeSet::new();
        for row in claims {
            if row.try_get::<bool, _>("company_internal")? {
                jobs.insert(row.try_get::<&str, _>("job_id")?);
            }
        }
        let mut anchors = Self::default();
        if !jobs.is_empty() {
            // Stream all active slots. Limit the retained jobs, not the
            // number of teaching days for a legitimate long-running course.
            let mut rows = sqlx::query(ANCHORS)
                .bind(jobs.into_iter().collect::<Vec<_>>())
                .fetch(db);
            while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
                anchors.observe(&row?)?;
            }
        }
        Ok(anchors)
    }
}

// Without a known price or billing owner, revenue is unknown. A secondary
// claim for a priced job adds zero revenue and still incurs its full fee.
pub(super) fn internal_revenue(first: Option<bool>, amount: Option<&str>) -> Option<&str> {
    let first = first?;
    amount.map(|raw| if first { raw } else { "0" })
}
