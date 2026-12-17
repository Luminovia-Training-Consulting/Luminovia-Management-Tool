//! Course publication guards and lock-only views. The writer may lock
//! selected inputs without gaining permission to change source columns.
use super::{provision::view, schedule_views::scoped};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::InnerJoin,
    Query, SelectStatement,
    extension::postgres::{PgBinOper, PgExpr},
};
use std::io::{self, Write};

fn field(source: &'static str, column: &'static str) -> SelectStatement {
    Query::select()
        .column(column)
        .from(("portal_publication", source))
        .take()
}

pub(super) fn locks(out: &mut impl Write) -> io::Result<()> {
    let course = || Expr::col("family").eq("course").and(Expr::col("internal"));
    let live = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("public", "course_runs"), "r")
            .and_where(Expr::col(("r", "id")).equals(("t", "target")))
            .and_where(Expr::col(("r", "archived_at")).is_null())
            .take(),
    );
    let companies = Query::select()
        .column("company")
        .from_as(("portal_publication", "target"), "t")
        .and_where(Expr::col(("t", "family")).eq("job").or(live))
        .take();
    let permissions = Query::select()
        .expr(Expr::col("family").concatenate("s.manage"))
        .from(("portal_publication", "target"))
        .take();
    let id = || Expr::col("id");
    let locks: [(_, _, &[&str], _); 9] = [
        (
            "pin",
            ("private", "installation_identity"),
            &["installation_id"],
            Expr::col("singleton").and(scoped("course")),
        ),
        (
            "runs",
            ("public", "course_runs"),
            &["id"],
            id().in_subquery(field("due_reviews", "run_id")),
        ),
        (
            "jobs",
            ("public", "jobs"),
            &["id", "status"],
            id().in_subquery(field("due_jobs", "job_id")),
        ),
        (
            "company",
            ("public", "organisations"),
            &["id"],
            Expr::col("archived_at")
                .is_null()
                .and(id().in_subquery(companies)),
        ),
        (
            "premium",
            ("private", "company_premium_settings"),
            &["organisation_id"],
            Expr::col("enabled").and(Expr::col("activation")).and(
                Expr::col("organisation_id")
                    .in_subquery(field("target", "company").and_where(course()).take()),
            ),
        ),
        (
            "platform",
            ("private", "platform_lms_settings"),
            &["singleton"],
            Expr::col("singleton")
                .and(Expr::col("enabled"))
                .and(Expr::exists(
                    field("target", "company").and_where(course()).take(),
                )),
        ),
        (
            "reviewer",
            ("public", "profiles"),
            &["id"],
            Expr::col("active").and(id().in_subquery(field("target", "actor"))),
        ),
        (
            "roles",
            ("public", "user_roles"),
            &["role"],
            Expr::col("user_id").in_subquery(field("reviewer", "id")),
        ),
        (
            "permissions",
            ("public", "role_permissions"),
            &["role"],
            Expr::col("role")
                .in_subquery(field("roles", "role"))
                .and(Expr::col("permission").in_subquery(permissions)),
        ),
    ];
    for (name, table, columns, gate) in locks {
        let sql = Query::select()
            .columns(columns.iter().copied())
            .expr_as(true, "lock_only")
            .from(table)
            .and_where(gate)
            .take();
        view(out, name, sql, super::provision::Access::Lock)?;
    }
    Ok(())
}

pub(super) fn licence() -> SelectStatement {
    let now = || Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    Query::select()
        .column(("a", "installation_id"))
        .from_as(("private", "installation_verified_licence"), "l")
        .join_as(
            InnerJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("l", "installation_id")),
        )
        .join_as(
            InnerJoin,
            ("portal_publication", "pin"),
            "i",
            Expr::col(("i", "installation_id")).equals(("a", "installation_id")),
        )
        .and_where(
            Expr::col(("l", "terms"))
                .binary(PgBinOper::CastJsonField, "release_commit")
                .eq(Expr::col(("a", "release_commit"))),
        )
        .and_where(now().gte(Expr::col(("l", "starts_at"))))
        .and_where(now().lt(Expr::col(("l", "expires_at"))))
        .take()
}

pub(super) fn course_authority() -> SelectStatement {
    let has = |name: &'static str| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("portal_publication", name))
                .take(),
        )
    };
    Query::select()
        .column(sea_query::Asterisk)
        .from(("portal_publication", "target"))
        .and_where(Expr::col("family").eq("course"))
        .and_where(has("company"))
        .and_where(has("permissions"))
        .and_where(
            Expr::col("internal")
                .and(has("platform"))
                .and(has("premium"))
                .or(Expr::col("internal").not().and(has("licence"))),
        )
        .take()
}
fn versions(source: &'static str) -> SelectStatement {
    Query::select()
        .columns(["target", "published", "draft"])
        .from(("portal_publication", source))
        .take()
}
pub(super) fn review() -> SelectStatement {
    Query::select()
        .columns(["scheduler_id", "state", "publish_at"])
        .from(("private", "course_curriculum_reviews"))
        .and_where(
            Expr::tuple(["run_id", "published_version", "draft_version"].map(Expr::col))
                .in_subquery(
                    versions("target")
                        .and_where(Expr::col("family").eq("course"))
                        .take(),
                ),
        )
        .and_where(Expr::col("state").is_in(["scheduled", "blocked", "published"]))
        .take()
}
pub(super) fn draft() -> SelectStatement {
    Query::select()
        .columns(["course_run_id", "content"])
        .expr_as(true, "lock_only")
        .from(("private", "course_content_drafts"))
        .and_where(
            Expr::tuple(["course_run_id", "base_version", "version"].map(Expr::col))
                .in_subquery(versions("course_authority")),
        )
        .take()
}
fn next_revision() -> Expr {
    Expr::col(("r", "version"))
        .eq(Expr::col(("t", "published")).add(1))
        .and(Expr::col(("r", "published_by")).equals(("t", "actor")))
}
pub(super) fn revisions() -> SelectStatement {
    let matching = Query::select()
        .expr(1)
        .from_as(("portal_publication", "course_authority"), "t")
        .join_as(
            InnerJoin,
            ("portal_publication", "draft"),
            "d",
            Expr::col(("d", "course_run_id")).equals(("t", "target")),
        )
        .and_where(Expr::col(("t", "target")).equals(("r", "course_run_id")))
        .and_where(next_revision())
        .and_where(Expr::col(("r", "content")).equals(("d", "content")))
        .take();
    Query::select()
        .columns(["course_run_id", "version", "content", "published_by"])
        .from_as(("private", "course_content_revisions"), "r")
        .and_where(Expr::exists(matching))
        .take()
}
pub(super) fn enrolments() -> SelectStatement {
    let matching = Query::select()
        .expr(1)
        .from_as(("portal_publication", "course_authority"), "t")
        .join_as(
            InnerJoin,
            ("private", "course_content_revisions"),
            "r",
            Expr::col(("r", "course_run_id"))
                .equals(("t", "target"))
                .and(next_revision()),
        )
        .and_where(Expr::col(("e", "course_run_id")).equals(("t", "target")))
        .and_where(
            Expr::col(("e", "course_content_version"))
                .is_null()
                .or(Expr::col(("e", "course_content_version")).equals(("r", "version"))),
        )
        .take();
    Query::select()
        .column("course_content_version")
        .from_as(("public", "course_enrolments"), "e")
        .and_where(Expr::col("status").eq("enrolled"))
        .and_where(Expr::exists(matching))
        .take()
}
