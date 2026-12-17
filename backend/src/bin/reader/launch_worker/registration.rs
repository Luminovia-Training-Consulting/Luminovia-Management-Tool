use crate::commands::member;
use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Func, PostgresQueryBuilder, Query, SelectStatement};
use std::io::{self, Write};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn courses(field: &'static str, internal: bool) -> SelectStatement {
    let mut query = Query::select();
    query
        .column(field)
        .from(("private", "lw_course"))
        .and_where(Expr::col("op").eq("register"));
    if internal {
        query.and_where(Expr::col("edition").eq("internal"));
    }
    query
}
fn lock(
    table: (&'static str, &'static str),
    field: &'static str,
    condition: Expr,
) -> SelectStatement {
    Query::select()
        .column(field)
        .from(table)
        .and_where(condition)
        .take()
}
fn grant() -> SelectStatement {
    let course = Query::select()
        .expr(1)
        .from_as(("private", "lw_course"), "c")
        .and_where(c("c", "op").eq("register"))
        .and_where(c("c", "proof").equals(("g", "token_hash")))
        .and_where(c("c", "id").equals(("g", "run_id")))
        .take();
    Query::select()
        .columns([
            "run_id",
            "actor",
            "session_id",
            "provider_origin",
            "jwks_uri",
            "verification_key",
            "allow_roster",
            "allow_grades",
        ])
        .from_as(("private", "lti_registration_grants"), "g")
        .and_where(c("g", "expires_at").gt(Func::cust("clock_timestamp")))
        .and_where(Expr::exists(course))
        .take()
}
fn session() -> SelectStatement {
    let targets = Query::select()
        .columns(["session_id", "actor"])
        .from(("private", "lw_grant"))
        .take();
    lock(
        ("auth", "sessions"),
        "id",
        Expr::tuple([Expr::col("id"), Expr::col("user_id")])
            .in_subquery(targets)
            .and(
                Expr::col("not_after")
                    .is_null()
                    .or(Expr::col("not_after").gt(Func::cust("clock_timestamp"))),
            ),
    )
}
fn manager() -> SelectStatement {
    let permit = Query::select()
        .expr(1)
        .from_as(("private", "lw_roles"), "u")
        .join_as(
            InnerJoin,
            ("public", "role_permissions"),
            "r",
            c("r", "role").equals(("u", "role")),
        )
        .and_where(c("r", "permission").eq("courses.manage"))
        .take();
    Query::select()
        .columns([("g", "actor"), ("g", "run_id"), ("g", "verification_key")])
        .from_as(("private", "lw_grant"), "g")
        .join_as(
            InnerJoin,
            ("private", "lw_session"),
            "s",
            c("s", "id").equals(("g", "session_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "lw_profile"),
            "p",
            c("p", "id").equals(("g", "actor")),
        )
        .and_where(Expr::exists(permit))
        .take()
}
fn pending() -> SelectStatement {
    let matching = Query::select()
        .expr(1)
        .from_as(("private", "lw_manager"), "m")
        .and_where(c("m", "run_id").equals(("t", "run_id")))
        .and_where(c("m", "verification_key").equals(("t", "tool_public_key")))
        .take();
    Query::select()
        .columns([
            "id",
            "run_id",
            "title",
            "client_id",
            "login_uri",
            "redirect_uri",
            "target_uri",
            "active",
            "tool_public_key",
            "nrps_enabled",
            "ags_enabled",
            "deep_link_uri",
            "registration_scopes",
        ])
        .from_as(("private", "lti_course_registrations"), "t")
        .and_where(c("t", "active").not())
        .and_where(Expr::exists(matching))
        .take()
}
pub(super) fn install(out: &mut impl Write) -> io::Result<()> {
    for (name, query, rights) in [
        (
            "run",
            lock(
                ("public", "course_runs"),
                "id",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").in_subquery(courses("id", false))),
            ),
            "select,update(id)",
        ),
        (
            "platform",
            lock(
                ("private", "platform_lms_settings"),
                "singleton",
                Expr::col("singleton")
                    .and(Expr::col("enabled"))
                    .and(Expr::exists(courses("id", true))),
            ),
            "select,update(singleton)",
        ),
        (
            "org",
            lock(
                ("public", "organisations"),
                "id",
                Expr::col("archived_at")
                    .is_null()
                    .and(Expr::col("id").in_subquery(courses("organisation_id", false))),
            ),
            "select,update(id)",
        ),
        (
            "premium",
            lock(
                ("private", "company_premium_settings"),
                "organisation_id",
                Expr::col("enabled").and(Expr::col("activation")).and(
                    Expr::col("organisation_id").in_subquery(courses("organisation_id", true)),
                ),
            ),
            "select,update(organisation_id)",
        ),
        ("grant", grant(), "select,delete,update(run_id)"),
    ] {
        super::view(out, name, &query, rights)?;
    }
    let discovery = Query::select()
        .expr_as(
            Expr::from(Func::cust("to_regclass").arg("auth.sessions")).is_not_null(),
            "native_sessions",
        )
        .to_string(PostgresQueryBuilder);
    writeln!(out, "{discovery} \\gset\n\\if :native_sessions")?;
    super::view(out, "session", &session(), "select,update(id)")?;
    writeln!(out, r"\else")?;
    let fallback = Query::select()
        .expr_as(Expr::val(Option::<String>::None).cast_as("uuid"), "id")
        .and_where(Expr::val(false))
        .take();
    super::view(out, "session", &fallback, "select")?;
    writeln!(out, r"\endif")?;
    let actor_run = Query::select()
        .columns(["actor", "run_id"])
        .from(("private", "lw_manager"))
        .take();
    let audit = Query::select()
        .columns(["actor_id", "action", "resource_id", "details"])
        .from(("public", "audit_events"))
        .and_where(Expr::col("action").eq("course.lti_dynamic_registration_staged"))
        .and_where(
            Expr::tuple([Expr::col("actor_id"), Expr::col("resource_id")]).in_subquery(actor_run),
        )
        .take();
    for (name, query, rights) in [
        (
            "profile",
            lock(
                ("public", "profiles"),
                "id",
                Expr::col("active").and(member("id", "lw_grant", "actor")),
            ),
            "select,update(id)",
        ),
        (
            "roles",
            lock(
                ("public", "user_roles"),
                "role",
                member("user_id", "lw_grant", "actor"),
            ),
            "select,update(role)",
        ),
        ("manager", manager(), "select"),
        (
            "existing",
            lock(
                ("private", "lti_course_registrations"),
                "id",
                member("run_id", "lw_manager", "run_id"),
            ),
            "select",
        ),
        ("pending", pending(), "select,insert"),
        ("audit", audit, "insert"),
    ] {
        super::view(out, name, &query, rights)?;
    }
    Ok(())
}
