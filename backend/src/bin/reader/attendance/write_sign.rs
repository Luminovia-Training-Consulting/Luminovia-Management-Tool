use crate::commands::{Commands, distinct, scalar_field, uid};
use sea_query::{Expr, ExprTrait, Func, Query};

fn entry() -> Expr {
    let scope = Query::select()
        .expr(1)
        .from_as(("private", "att_sign_scope"), "x")
        .and_where(Expr::col(("x", "blocked")).not())
        .and_where(Expr::col(("x", "id")).equals(("course_lesson_log_versions", "session_id")))
        .and_where(
            Expr::col(("x", "course_run_id"))
                .equals(("course_lesson_log_versions", "course_run_id")),
        )
        .and_where(
            distinct(
                Expr::col(("x", "organisation_id")),
                Expr::col(("course_lesson_log_versions", "organisation_id")),
            )
            .not(),
        )
        .and_where(
            Expr::col(("x", "starts_at")).equals(("course_lesson_log_versions", "scheduled_start")),
        )
        .and_where(
            Expr::col(("x", "ends_at")).equals(("course_lesson_log_versions", "scheduled_end")),
        )
        .and_where(Expr::col(("x", "ends_at")).lte(Func::cust("statement_timestamp")))
        .take();
    Expr::col("lecturer_id").eq(uid()).and(Expr::exists(scope))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let claim = Expr::col("id")
        .eq(scalar_field("att_sign_scope", "claim_id"))
        .and(
            Expr::col("lecturer_id")
                .eq(uid())
                .and(Expr::col("status").eq("confirmed")),
        );
    let session = Expr::col("id")
        .eq(scalar_field("att_sign_scope", "id"))
        .and(Expr::col("released_at").is_null());
    let entry = entry();
    let allowed = Expr::exists(
        Query::select()
            .expr(1)
            .from(("private", "att_sign_scope"))
            .take(),
    );
    c.install_built(
        "att_sign_",
        allowed,
        &[
            (
                "claim",
                "id",
                "public.job_claims",
                claim,
                "select,update(id)",
            ),
            (
                "session",
                "id",
                "public.assignment_sessions",
                session,
                "select,update(id)",
            ),
            (
                "entry",
                concat!(
                    "session_id,revision,course_run_id,organisation_id,",
                    "lecturer_id,lecturer_name,scheduled_start,scheduled_end,",
                    "time_zone,topic,description,request_id,signed_at",
                ),
                "private.course_lesson_log_versions",
                entry,
                concat!(
                    "select,insert(session_id,revision,course_run_id,",
                    "organisation_id,lecturer_id,lecturer_name,scheduled_start,",
                    "scheduled_end,time_zone,topic,description,request_id)",
                ),
            ),
        ],
    )
}
