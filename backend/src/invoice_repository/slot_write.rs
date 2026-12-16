//! One conflict check for a whole confirmed assignment. The caller retains
//! its original scoped insert view and any surrounding savepoint.
use super::{
    ReadError,
    period::{stamp, utc},
};
use sqlx::PgConnection;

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
    // The reader compares the statement byte for byte with current_query().
    // Compile both the scoped view names and its command from the same literals.
    fn binding(self) -> (&'static str, &'static str, &'static str) {
        macro_rules! target {
            ($claims:literal, $slots:literal) => {
                ($claims, $slots, concat!("insert into private.", $slots, "(claim_id,lecturer_id,starts_at,ends_at)
 select $1::text::uuid,$2::text::uuid,a::timestamptz,b::timestamptz from unnest($3::text[],$4::text[]) as x(a,b) /* reserved-session-v1 */"))
            };
        }
        match self {
            Self::Allocate => target!("allocate_claims", "allocate_slots"),
            Self::Import => target!("import_claims", "import_assignments"),
            Self::Recorded => target!("plan_cat_claims", "plan_cat_assignments"),
            Self::Correction => target!("correct_claims", "correct_slots"),
            Self::Consent => target!("replan_claims", "replan_slots"),
            Self::Academy => target!("academy_staff_claim", "academy_staff_sessions"),
        }
    }
    pub fn views(self) -> (&'static str, &'static str) {
        let (source, slots, _) = self.binding();
        (source, slots)
    }
    pub fn statement(self) -> &'static str {
        self.binding().2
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
        sqlx::query("select set_config('luminovia.slot_claim',$1,true),set_config('luminovia.slot_teacher',$2,true),set_config('luminovia.slot_source',$3,true)")
        .bind(claim).bind(teacher).bind(self.views().0).execute(&mut *db).await?;
        sqlx::query(LOCK)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1::text::uuid::text,0))")
            .bind(teacher)
            .execute(&mut *db)
            .await?;
        let windows = sqlx::query_as::<_, (String, String)>(BUSY)
            .bind(utc(first))
            .bind(utc(last))
            .fetch_all(&mut *db)
            .await?;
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
        let done = sqlx::query(self.statement())
            .persistent(false)
            .bind(claim)
            .bind(teacher)
            .bind(starts)
            .bind(ends)
            .execute(&mut *db)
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
        sqlx::query("select set_config('luminovia.slot_claim','',true),set_config('luminovia.slot_teacher','',true),set_config('luminovia.slot_source','',true)").execute(db).await?;
        Ok(done.rows_affected())
    }
}
pub const LOCK: &str = "select id from private.slot_writer_profile for share";
pub const BUSY: &str = "select starts_at::text,ends_at::text from private.slot_writer_busy b where b.ends_at>$1::text::timestamptz and b.starts_at<$2::text::timestamptz limit 50001";

// The exact query is pinned in the reader. Only course openings have a
// visible timestamp. Personal edges reveal their ordering, never their times.
// Close before opening at equal instants to allow back-to-back bookings.
pub const ACADEMY_BOUNDARIES: &str = "with staff as materialized (
    select p.teacher,p.blocked,t.time_zone,
    exists(select from private.academy_staff_link where released_at is null) assigned,
    exists(select from private.academy_assignment_other_request) prior_claim
    from private.academy_staff_target t cross join private.academy_staff_profile p
 )
 select s.teacher,s.blocked,s.time_zone,s.assigned,s.prior_claim,b.course_slot,b.opening,
 case when b.course_slot and b.opening then b.boundary_at::text end lesson_start
 from staff s left join private.academy_staff_boundaries b on s.teacher and not s.blocked and not s.assigned
 order by b.boundary_at,b.opening";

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
    let mut rows = sqlx::query(ACADEMY_BOUNDARIES).fetch(db);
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
