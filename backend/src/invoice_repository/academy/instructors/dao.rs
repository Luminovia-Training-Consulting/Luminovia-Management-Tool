//! Typed reads for instructor assignment and release state.
use sqlx::{PgConnection, Row};

pub(super) struct PreviousAssignment {
    pub course_id: String,
    pub instructor_id: String,
    pub claim_id: String,
    pub status: String,
}

pub(super) async fn teacher_eligible(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let locked =
        sqlx::query("select id from private.academy_staff_teacher_lock where active for share")
            .fetch_optional(&mut *db)
            .await?
            .is_some();
    if !locked {
        return Ok(false);
    }
    Ok(
        sqlx::query_scalar("select teacher from private.academy_staff_profile")
            .fetch_optional(&mut *db)
            .await?
            .unwrap_or(false),
    )
}

pub(super) async fn previous_assignment(
    db: &mut PgConnection,
) -> Result<Option<PreviousAssignment>, sqlx::Error> {
    let Some(row) = sqlx::query("select course_id::text,instructor_id::text,claim_id::text,status from private.academy_assignment_previous")
        .fetch_optional(&mut *db).await? else { return Ok(None); };
    Ok(Some(PreviousAssignment {
        course_id: row.try_get("course_id")?,
        instructor_id: row.try_get("instructor_id")?,
        claim_id: row.try_get("claim_id")?,
        status: row.try_get("status")?,
    }))
}
