//! Shared bounded reminder windows for user refresh and the relay worker.
use super::{
    ReadError,
    period::{shift, stamp, utc},
};
use jiff::Timestamp;
use sqlx::PgConnection;

fn expiry_limit(reference: Timestamp) -> Result<Timestamp, ReadError> {
    shift(reference, 30 * 24 * 3600)
}

// Match the inclusive start and exclusive expiry boundaries used when
// finding due reminders. Recheck at delivery because a lease can wait.
pub(super) fn contract_due(
    reference: Timestamp,
    start: Option<&str>,
    end: Option<&str>,
) -> Result<bool, ReadError> {
    let active = match start {
        None | Some("infinity") => false,
        Some("-infinity") => true,
        Some(raw) => stamp(raw)? <= reference,
    };
    if !active {
        return Ok(false);
    }
    match end {
        None | Some("infinity" | "-infinity") => Ok(false),
        Some(raw) => {
            let expires = stamp(raw)?;
            Ok(reference < expires && expires <= expiry_limit(reference)?)
        }
    }
}

pub(super) struct Window {
    reference: String,
    day: String,
    month: String,
    week: String,
}
impl Window {
    pub(super) fn new(reference: Timestamp) -> Result<Self, ReadError> {
        Ok(Self {
            reference: utc(reference),
            day: utc(shift(reference, 24 * 3600)?),
            month: utc(expiry_limit(reference)?),
            week: utc(shift(reference, -7 * 24 * 3600)?),
        })
    }

    pub(super) async fn due(
        &self,
        db: &mut PgConnection,
    ) -> Result<Vec<(String, String)>, ReadError> {
        const SOURCES: &str = "(select 'session_reminder' as kind,id::text from private.notice_upcoming s
 where starts_at>$1::text::timestamptz and starts_at<=$2::text::timestamptz order by s.starts_at,s.id limit 200)
 union all (select 'contract_expiring',id::text from private.notice_agreements c
 where status='active' and revoked_at is null and effective_from<=$1::text::timestamptz
 and expires_at>$1::text::timestamptz and expires_at<=$3::text::timestamptz order by c.expires_at,c.id limit 200)
 union all (select 'task_due',id::text from private.work_visible t where assignee_id=auth.uid() and state in ('open','doing')
 and due_at between $4::text::timestamptz and $2::text::timestamptz order by t.due_at,t.id limit 500)
 union all (select 'qualification_expiring',id::text from private.notice_topics l where valid_until>$1::text::timestamptz and
 valid_until<=$3::text::timestamptz order by l.valid_until,l.id limit 100)";
        Ok(sqlx::query_as(SOURCES)
            .bind(&self.reference)
            .bind(&self.day)
            .bind(&self.month)
            .bind(&self.week)
            .fetch_all(db)
            .await?)
    }
}
