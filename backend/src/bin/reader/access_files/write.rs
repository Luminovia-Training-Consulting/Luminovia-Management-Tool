use crate::commands::{Commands, member, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    let retained = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(("private", "access_file_retained_run"))
            .take(),
    );
    c.install_built(
        "access_file_lock_",
        retained,
        &[
            (
                "actor",
                "id",
                "public.profiles",
                Expr::col("id").eq(uid()).and(Expr::col("active")),
                "select,update(id)",
            ),
            (
                "role",
                "user_id",
                "public.user_roles",
                Expr::col("user_id")
                    .eq(uid())
                    .and(Expr::col("role").eq("admin")),
                "select,update(user_id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                member("id", "access_file_retained_run", "org"),
                "select,update(id)",
            ),
            (
                "run",
                "id",
                "public.course_runs",
                member("id", "access_file_retained_run", "id"),
                "select,update(id)",
            ),
        ],
    )?;
    let inspection = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "access_file_chat"), "f")
            .join_as(
                JoinType::InnerJoin,
                ("private", "access_file_keys"),
                "a",
                Expr::col(("a", "org")).equals(("f", "organisation_id")),
            )
            .and_where(Expr::col(("f", "run_id")).equals(("audit_events", "resource_id")))
            .and_where(Expr::col(("a", "admin")))
            .and_where(Expr::col(("a", "internal")))
            .take(),
    );
    let scoped = Expr::col("action")
        .eq("course.chat_inspected")
        .and(inspection)
        .or(Expr::col("action")
            .eq("course.retained_file_download_authorized")
            .and(member("resource_id", "access_file_retained", "run_id")));
    c.install_built(
        "access_file_",
        Expr::col("actor_id").eq(uid()),
        &[(
            "audit",
            "actor_id,action,resource_id,details",
            "public.audit_events",
            scoped,
            "insert",
        )],
    )
}
