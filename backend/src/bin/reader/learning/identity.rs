use crate::commands::{scalar_field, uid};
use crate::reader_scope::{grant, teaching_role};
use sea_query::JoinType::{CrossJoin, InnerJoin, LeftJoin};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn source(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", table), alias)
        .take()
}
pub(super) fn learning_actor() -> SelectStatement {
    Query::select()
        .column(("p", "time_zone"))
        .expr_as(teaching_role(), "personal")
        .expr_as(grant("courses.manage"), "staff")
        .from_as(("public", "profiles"), "p")
        .join_as(
            CrossJoin,
            ("private", "installation_identity"),
            "i",
            Expr::val(true),
        )
        .join_as(
            LeftJoin,
            ("private", "platform_lms_settings"),
            "s",
            c("s", "singleton").equals(("i", "singleton")),
        )
        .and_where(c("p", "id").eq(uid()))
        .and_where(scalar_field("reader_identity", "operational"))
        .and_where(c("i", "edition").ne("internal").or(c("s", "enabled")))
        .take()
}
pub(super) fn learning_organisations() -> SelectStatement {
    let membership = source("reader_lms_clients", "x")
        .and_where(c("x", "organisation_id").equals(("o", "id")))
        .take();
    let premium = source("company_premium_settings", "s")
        .and_where(c("s", "organisation_id").equals(("o", "id")))
        .and_where(c("s", "enabled"))
        .and_where(c("s", "activation"))
        .take();
    let now = || Func::cust("statement_timestamp");
    let external = c("i", "edition")
        .ne("internal")
        .and(c("i", "starts_at").lte(now()))
        .and(c("i", "grace_until").gt(now()))
        .and(c("i", "licensed_release").equals(("i", "installed_release")))
        .and(c("i", "modules").eq(Expr::val(r#"["lms"]"#).cast_as("jsonb")));
    Query::select()
        .columns([("o", "id"), ("o", "name"), ("i", "edition")])
        .expr_as(Expr::exists(membership), "company")
        .from_as(("public", "organisations"), "o")
        .join_as(
            CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(c("o", "archived_at").is_null())
        .and_where(Expr::exists(source("learning_actor", "a")))
        .and_where(
            c("i", "edition")
                .eq("internal")
                .and(Expr::exists(premium))
                .or(external),
        )
        .take()
}
pub(super) fn learning_teachers() -> SelectStatement {
    let blocked = source("company_lecturer_blocks", "b")
        .and_where(c("b", "organisation_id").equals(("o", "id")))
        .and_where(c("b", "lecturer_id").equals(("c", "lecturer_id")))
        .and_where(c("b", "blocked"))
        .take();
    let instructor = source("academy_course_instructors", "t")
        .and_where(c("t", "course_id").equals(("r", "id")))
        .and_where(c("t", "instructor_id").equals(("c", "lecturer_id")))
        .and_where(c("t", "claim_id").equals(("c", "id")))
        .and_where(c("t", "released_at").is_null())
        .take();
    Query::select()
        .column(("j", "course_run_id"))
        .from_as(("public", "jobs"), "j")
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            c("c", "job_id").equals(("j", "id")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            c("r", "id").equals(("j", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_organisations"),
            "o",
            c("o", "id").equals(("r", "organisation_id")),
        )
        .and_where(c("c", "status").eq("confirmed"))
        .and_where(c("c", "lecturer_id").eq(uid()))
        .and_where(Expr::exists(
            source("learning_actor", "a")
                .and_where(c("a", "personal"))
                .take(),
        ))
        .and_where(Expr::exists(blocked).not())
        .and_where(
            c("o", "edition")
                .eq("internal")
                .or(Expr::exists(instructor)),
        )
        .take()
}
