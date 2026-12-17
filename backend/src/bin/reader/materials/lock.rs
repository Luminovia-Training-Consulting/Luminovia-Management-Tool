use crate::commands::{Commands, path, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let paths = [
        "/rpc/course_content_action",
        "/rpc/course_h5p_action",
        "/rpc/course_scorm_action",
        "/rpc/save_course_scorm_runtime",
    ];
    let material_course = |filter: Option<Expr>| {
        let mut q = Query::select();
        q.column("id").from(("private", "materials_course"));
        if let Some(expr) = filter {
            q.and_where(expr);
        }
        q.take()
    };
    let companies = Query::select()
        .column("organisation_id")
        .from(("private", "materials_course"))
        .take();
    let claims = Query::select()
        .column(("j", "id"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_course"),
            "c",
            Expr::col(("c", "id")).equals(("j", "course_run_id")),
        )
        .take();
    let gate = path().is_in(paths).and(Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "materials_course"))
            .and_where(Expr::col("writable"))
            .take(),
    ));
    c.install_built(
        "materials_lock_",
        gate,
        &[
            (
                "installation",
                "singleton",
                "private.installation_identity",
                Expr::col("singleton"),
                "select,update(singleton)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                Expr::col("id").in_subquery(material_course(None)),
                "select,update(id)",
            ),
            (
                "platform",
                "enabled",
                "private.platform_lms_settings",
                Expr::col("enabled"),
                "select,update(enabled)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id").in_subquery(companies.clone()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                Expr::col("organisation_id")
                    .in_subquery(companies)
                    .and(Expr::col("enabled"))
                    .and(Expr::col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "account",
                "id",
                "auth.users",
                Expr::col("id").eq(uid()),
                "select,update(id)",
            ),
            (
                "profile",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "user_id,role",
                "public.user_roles",
                Expr::col("user_id").eq(uid()),
                "select,update(user_id)",
            ),
            (
                "client",
                "user_id",
                "public.client_organisation_memberships",
                Expr::col("user_id").eq(uid()).and(
                    Expr::col("organisation_id").in_subquery(
                        Query::select()
                            .column("organisation_id")
                            .from(("private", "materials_course"))
                            .take(),
                    ),
                ),
                "select,update(user_id)",
            ),
            (
                "claims",
                "id",
                "public.job_claims",
                Expr::col("lecturer_id")
                    .eq(uid())
                    .and(Expr::col("status").eq("confirmed"))
                    .and(Expr::col("job_id").in_subquery(claims)),
                "select,update(id)",
            ),
            (
                "learner",
                "user_id",
                "public.course_enrolments",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("status").is_in(["enrolled", "completed"]))
                    .and(
                        Expr::col("course_run_id")
                            .in_subquery(material_course(Some(Expr::col("learner")))),
                    ),
                "select,update(user_id)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                Expr::col("actor_id")
                    .eq(uid())
                    .and(
                        Expr::col("resource_id")
                            .in_subquery(material_course(Some(Expr::col("staff")))),
                    )
                    .and(Expr::col("action").like("course.content.%").or(
                        Expr::col("action").is_in([
                            "course.scorm_publish",
                            "course.scorm_withdraw",
                            "course.h5p_publish",
                            "course.h5p_withdraw",
                        ]),
                    )),
                "insert",
            ),
        ],
    )
}
