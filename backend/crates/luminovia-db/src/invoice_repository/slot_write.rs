//! One conflict check for a whole confirmed assignment. The caller retains
//! its original scoped insert view and any surrounding savepoint.
use super::{
    ReadError,
    period::{stamp, utc},
};
use sqlx::PgConnection;
mod dao;
pub use dao::{
    JobSlots, academy_signature, busy_signature, insert_signature, job_slot_hooks,
    profile_signature,
};

type Result<T> = std::result::Result<T, ReadError>;
#[derive(Clone, Copy)]
pub enum Target {
    Allocate,
    Import,
    Recorded,
    Correction,
    Consent,
    Academy,
}
impl Target {
    pub const ALL: [Self; 6] = [
        Self::Allocate,
        Self::Import,
        Self::Recorded,
        Self::Correction,
        Self::Consent,
        Self::Academy,
    ];
    pub fn views(self) -> (&'static str, &'static str) {
        match self {
            Self::Allocate => ("allocate_claims", "allocate_slots"),
            Self::Import => ("import_claims", "import_assignments"),
            Self::Recorded => ("plan_cat_claims", "plan_cat_assignments"),
            Self::Correction => ("correct_claims", "correct_slots"),
            Self::Consent => ("replan_claims", "replan_slots"),
            Self::Academy => ("academy_staff_claim", "academy_staff_sessions"),
        }
    }
    pub(super) async fn write(
        self,
        db: &mut PgConnection,
        claim: &str,
        teacher: &str,
        slots: Vec<(String, String)>,
    ) -> Result<u64> {
        if slots.is_empty() {
            return Ok(0);
        }
        if slots.len() > 50000 {
            return Err(ReadError::TooLarge);
        }
        let mut spans = slots
            .iter()
            .map(|(a, b)| {
                let parse = |s: &str| {
                    stamp(s)
                        .or_else(|_| s.parse::<jiff::Timestamp>().map_err(|_| ReadError::Invalid))
                };
                let (a, b) = (parse(a)?, parse(b)?);
                if a >= b || a.as_nanosecond() % 1000 != 0 || b.as_nanosecond() % 1000 != 0 {
                    return Err(ReadError::Invalid);
                }
                Ok((a, b))
            })
            .collect::<Result<Vec<_>>>()?;
        spans.sort_unstable();
        if spans.windows(2).any(|w| w[0].1 > w[1].0) {
            return Err(ReadError::Conflict);
        }
        let (first, last) = (spans[0].0, spans[spans.len() - 1].1);
        local_context!(&mut *db,
            "slot_claim" => claim,
            "slot_teacher" => teacher,
            "slot_source" => self.views().0,
        )
        .await?;
        if !dao::lock(db).await? {
            return Err(ReadError::Denied);
        }
        crate::invoice_repository::context_dao::Lock::identifier("", teacher)
            .acquire(&mut *db)
            .await?;
        let windows = dao::windows(db, utc(first), utc(last)).await?;
        if windows.len() > 50000 {
            return Err(ReadError::TooLarge);
        }
        for (a, b) in windows {
            let (a, b) = (stamp(&a)?, stamp(&b)?);
            let next = spans.partition_point(|&(_, end)| end <= a);
            if spans.get(next).is_some_and(|&(start, _)| start < b) {
                return Err(ReadError::Conflict);
            }
        }
        let (starts, ends): (Vec<_>, Vec<_>) =
            spans.into_iter().map(|(a, b)| (utc(a), utc(b))).unzip();
        let done = dao::reserve(db, self, claim, teacher, starts, ends)
            .await
            .map_err(|e| {
                if e.as_database_error().and_then(|d| d.code()).as_deref() == Some("23P01") {
                    ReadError::Conflict
                } else {
                    e.into()
                }
            })?;
        if done.rows_affected() != slots.len() as u64 {
            return Err(ReadError::Conflict);
        }
        local_context!(db,
            "slot_claim" => "",
            "slot_teacher" => "",
            "slot_source" => "",
        )
        .await?;
        Ok(done.rows_affected())
    }
}

pub(super) struct AcademyCheck {
    pub teacher: bool,
    pub blocked: bool,
    pub zone: String,
    pub assigned: bool,
    pub prior_claim: bool,
    pub first: Option<jiff::Timestamp>,
    pub conflict: bool,
}

pub(super) async fn academy_check(db: &mut PgConnection) -> Result<Option<AcademyCheck>> {
    use sqlx::Row;
    let mut rows = dao::boundaries(db);
    let mut course = 0_u64;
    let mut busy = 0_u64;
    let mut check = None;
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        if check.is_none() {
            check = Some(AcademyCheck {
                teacher: row.try_get("teacher")?,
                blocked: row.try_get("blocked")?,
                zone: row.try_get("time_zone")?,
                assigned: row.try_get("assigned")?,
                prior_claim: row.try_get("prior_claim")?,
                first: None,
                conflict: false,
            });
        }
        let state = check.as_mut().ok_or(ReadError::Invalid)?;
        let Some(lesson) = row.try_get::<Option<bool>, _>("course_slot")? else {
            continue;
        };
        let opening: bool = row.try_get("opening")?;
        if lesson && opening && state.first.is_none() {
            state.first = Some(stamp(row.try_get("lesson_start")?)?);
        }
        let count = if lesson { &mut course } else { &mut busy };
        *count = if opening {
            count.checked_add(1).ok_or(ReadError::TooLarge)?
        } else {
            count.checked_sub(1).ok_or(ReadError::Invalid)?
        };
        state.conflict |= course > 0 && busy > 0;
    }
    if course != 0 || busy != 0 {
        return Err(ReadError::Invalid);
    }
    Ok(check)
}

#[cfg(test)]
mod test_dao;
