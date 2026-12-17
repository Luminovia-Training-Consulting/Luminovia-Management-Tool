use crate::commands::{Commands, member, setting, uid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let scope = Query::select()
        .expr(1)
        .from(("private", "plan_tool_scope"))
        .take();
    c.install_built(
        "plan_tool_lock_",
        Expr::exists(scope),
        &[
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id")
                    .cast_as("text")
                    .eq(setting("luminovia.plan_tool_run"))
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                Expr::col("singleton")
                    .eq(true)
                    .and(Expr::col("enabled").eq(true)),
                "select,update(singleton)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "plan_tool_scope", "organisation_id")
                    .and(Expr::col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                member("organisation_id", "plan_tool_scope", "organisation_id")
                    .and(Expr::col("enabled").eq(true))
                    .and(Expr::col("activation").eq(true)),
                "select,update(organisation_id)",
            ),
            (
                "roles",
                "role,user_id",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "claims",
                "id",
                "public.job_claims",
                Expr::col("lecturer_id")
                    .eq(uid())
                    .and(Expr::col("status").eq("confirmed"))
                    .and(
                        Expr::col("job_id").in_subquery(
                            Query::select()
                                .column(("j", "id"))
                                .from_as(("public", "jobs"), "j")
                                .join_as(
                                    sea_query::JoinType::InnerJoin,
                                    ("private", "plan_tool_scope"),
                                    "r",
                                    Expr::col(("r", "id")).equals(("j", "course_run_id")),
                                )
                                .take(),
                        ),
                    ),
                "select,update(id)",
            ),
        ],
    )
}
