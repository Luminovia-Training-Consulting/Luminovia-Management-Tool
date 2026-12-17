use crate::commands::member;
use crate::commands::{Commands, path, uid};
use sea_query::{Expr, ExprTrait, Query};
pub(crate) fn class_rating() -> Expr {
    Expr::col("rater_role")
        .eq("lecturer")
        .and(Expr::col("subject_kind").eq("class"))
        .and(Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", "class_claims"), "a")
                .and_where(Expr::col(("a", "course_id")).equals(("course_evaluations", "run_id")))
                .and_where(
                    Expr::col(("a", "class_id")).equals(("course_evaluations", "subject_id")),
                )
                .take(),
        ))
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let job = member("id", "class_claims", "job_id");
    let course = member("id", "class_claims", "course_id");
    let company = member("id", "class_claims", "organisation_id");
    let claim = member("id", "class_claims", "id");
    let slots = member("claim_id", "class_claims", "id");
    let own = Expr::col("user_id").eq(uid()).and(class_rating());
    c.install_built(
        "class_vote_",
        path().eq("/rpc/save_job_class_rating"),
        &[
            ("job", "id", "public.jobs", job, "select,update(id)"),
            (
                "course",
                "id",
                "public.course_runs",
                course,
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                company,
                "select,update(id)",
            ),
            (
                "claim",
                "id",
                "public.job_claims",
                claim,
                "select,update(id)",
            ),
            (
                "slots",
                "id,claim_id",
                "public.assignment_sessions",
                slots,
                "select,update(id)",
            ),
            (
                "own",
                "id,run_id,subject_id,available_via_dispatch",
                "private.course_evaluations",
                own,
                "select,update(available_via_dispatch)",
            ),
        ],
    )
}
