//! Shared bounded reminder windows for user refresh and the relay worker.
use super::{
    ReadError,
    period::{shift, stamp, utc},
};
use jiff::Timestamp;
use sqlx::PgConnection;
mod dao;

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
        Ok(dao::due(db, self).await?)
    }
}
