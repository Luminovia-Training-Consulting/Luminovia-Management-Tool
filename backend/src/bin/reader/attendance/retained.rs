use crate::commands::Commands;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn att_completions() -> SelectStatement {
    let members = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "att_members"), "m")
        .and_where(Expr::col(("m", "run_id")).equals(("r", "run_id")))
        .and_where(Expr::col(("m", "user_id")).equals(("r", "user_id")))
        .take();
    Query::select()
        .column(("r", "user_id"))
        .from_as(("private", "course_completion_records"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "att_session"),
            "s",
            Expr::col(("s", "run_id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("s", "user_key")).equals(("r", "user_id"))),
        )
        .and_where(Expr::col(("r", "revoked_at")).is_null())
        .and_where(Expr::exists(members))
        .take()
}
pub(super) fn att_retained() -> SelectStatement {
    let premium = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "profile_premium"), "p")
        .and_where(Expr::col(("p", "id")).equals(("r", "organisation_id")))
        .take();
    Query::select()
        .columns([("r", "id"), ("r", "organisation_id"), ("r", "time_zone")])
        .from_as(("public", "course_runs"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "att_keys"),
            "k",
            Expr::col(("k", "run_key")).equals(("r", "id")),
        )
        .and_where(Expr::col(("k", "route")).eq("/rpc/inspect_retained_course_attendance"))
        .and_where(Expr::col(("k", "admin")).eq(true))
        .and_where(Expr::col(("k", "edition")).eq("internal"))
        .and_where(Expr::col(("k", "enabled")).eq(true))
        .and_where(Expr::not(Expr::exists(premium)))
        .take()
}
pub(super) fn att_retained_marks() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("t", "id")), "session_id")
        .columns([("t", "starts_at"), ("t", "ends_at"), ("a", "user_id")])
        .expr_as(Expr::col(("p", "display_name")), "name")
        .columns([
            ("a", "state"),
            ("a", "register_status"),
            ("a", "arrival_at"),
            ("a", "departure_at"),
        ])
        .expr_as(Expr::col(("a", "staff_note")), "note")
        .from_as(("private", "att_retained"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "t",
            Expr::col(("t", "course_run_id")).equals(("r", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id")).equals(("t", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("a", "user_id")),
        )
        .take()
}
pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    c.install_built(
        "att_inspect_",
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "att_retained"))
                .take(),
        ),
        &[
            (
                "run",
                "id,time_zone,organisation_id",
                "public.course_runs",
                Expr::col("id").eq(Expr::SubQuery(
                    None,
                    Box::new(
                        Query::select()
                            .column("id")
                            .from(("private", "att_retained"))
                            .take()
                            .into(),
                    ),
                )),
                "select,update(id)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                Expr::col("id").eq(Expr::SubQuery(
                    None,
                    Box::new(
                        Query::select()
                            .column("organisation_id")
                            .from(("private", "att_retained"))
                            .take()
                            .into(),
                    ),
                )),
                "select,update(id)",
            ),
        ],
    )
}
