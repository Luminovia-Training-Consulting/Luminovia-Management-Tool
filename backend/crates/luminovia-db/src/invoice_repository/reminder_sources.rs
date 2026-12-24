//! Shared bounded reminder windows for user refresh and the relay worker.
use super::{
    ReadError,
    period::{shift, stamp, utc},
};
use jiff::Timestamp;
use sqlx::PgConnection;
mod dao;

const COURSE_START_LEAD_SECONDS: i64 = 72 * 3600;

fn expiry_limit(reference: Timestamp) -> Result<Timestamp, ReadError> {
    shift(reference, 30 * 24 * 3600)
}

fn course_start_limit(reference: Timestamp) -> Result<Timestamp, ReadError> {
    shift(reference, COURSE_START_LEAD_SECONDS)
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
    three_days: String,
    month: String,
    week: String,
}
impl Window {
    pub(super) fn new(reference: Timestamp) -> Result<Self, ReadError> {
        Ok(Self {
            reference: utc(reference),
            day: utc(shift(reference, 24 * 3600)?),
            three_days: utc(course_start_limit(reference)?),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn course_start_due(
        reference: Timestamp,
        first_session_start: Option<&str>,
    ) -> Result<bool, ReadError> {
        match first_session_start {
            None | Some("infinity" | "-infinity") => Ok(false),
            Some(raw) => {
                let starts_at = stamp(raw)?;
                Ok(reference < starts_at && starts_at <= course_start_limit(reference)?)
            }
        }
    }

    #[test]
    fn course_start_window_matches_72_hour_boundaries() {
        let now = "2026-12-20T10:00:00Z".parse::<Timestamp>().unwrap();
        let w = Window::new(now).unwrap();
        assert_eq!(w.three_days, "2026-12-23T10:00:00+00:00");

        assert!(course_start_due(now, Some("2026-12-23 09:00:00+00")).unwrap()); // 71h
        assert!(course_start_due(now, Some("2026-12-23 10:00:00+00")).unwrap()); // 72h exact
        assert!(!course_start_due(now, Some("2026-12-23 11:00:00+00")).unwrap()); // 73h
        assert!(!course_start_due(now, Some("2026-12-20 10:00:00+00")).unwrap()); // exact now
        assert!(!course_start_due(now, Some("2026-12-20 09:00:00+00")).unwrap()); // already started
        assert!(!course_start_due(now, None).unwrap());
        assert!(!course_start_due(now, Some("infinity")).unwrap());
        assert!(!course_start_due(now, Some("-infinity")).unwrap());
    }
}
