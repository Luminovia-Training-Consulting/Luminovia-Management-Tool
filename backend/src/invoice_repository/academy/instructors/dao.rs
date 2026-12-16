//! Typed reads for instructor assignment and release state.
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Expr, Query};
use sqlx::PgConnection;

pub(super) struct PreviousAssignment {
    pub course_id: String,
    pub instructor_id: String,
    pub claim_id: String,
    pub status: String,
}

pub(super) async fn teacher_eligible(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_staff_teacher_lock"))
            .and_where(Expr::col("active"))
            .lock_shared(),
    );
    if sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .is_none()
    {
        return Ok(false);
    }
    let (sql, args) = statement(
        Query::select()
            .column("teacher")
            .from(("private", "academy_staff_profile")),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?
        .unwrap_or(false))
}

pub(super) async fn previous_assignment(
    db: &mut PgConnection,
) -> Result<Option<PreviousAssignment>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("course_id"), "course_id")
            .expr_as(text("instructor_id"), "instructor_id")
            .expr_as(text("claim_id"), "claim_id")
            .column("status")
            .from(("private", "academy_assignment_previous")),
    );
    let row = sqlx::query_as_with(sql, args).fetch_optional(db).await?;
    Ok(row.map(
        |(course_id, instructor_id, claim_id, status)| PreviousAssignment {
            course_id,
            instructor_id,
            claim_id,
            status,
        },
    ))
}
