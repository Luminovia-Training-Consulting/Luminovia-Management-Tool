//! Typed attendance evidence actor and session projections.
use crate::reader_scope::grant;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

fn role(role: &'static str) -> Expr {
    Expr::exists(
        one("private", "reader_roles", "r")
            .and_where(Expr::col(("r", "role")).eq(role))
            .take(),
    )
}

pub(super) fn evidence_actor() -> SelectStatement {
    Query::select()
        .columns([("a", "id"), ("a", "finance")])
        .expr_as(Expr::col(("a", "personal")), "teacher")
        .expr_as(role("client"), "client")
        .expr_as(
            Expr::col(("a", "finance")).or(grant("courses.manage")),
            "manager",
        )
        .from_as(("private", "analytics_actor"), "a")
        .take()
}

pub(super) fn evidence_sessions() -> SelectStatement {
    let own = Expr::col(("c", "lecturer_id")).equals(("a", "id"));
    let draft: Expr = Expr::case(own.clone(), Expr::col(("d", "draft"))).into();
    Query::select()
        .column(("s", "id"))
        .expr_as(Expr::col(("c", "id")), "claim_id")
        .columns([
            ("c", "job_id"),
            ("j", "course_run_id"),
            ("j", "title"),
            ("p", "display_name"),
            ("s", "starts_at"),
            ("s", "ends_at"),
            ("j", "time_zone"),
            ("d", "status"),
            ("d", "version"),
            ("d", "latest_submission_id"),
        ])
        .expr_as(own, "own")
        .columns([("a", "manager"), ("a", "teacher")])
        .expr_as(Expr::col(("m", "organisation_id")).is_not_null(), "member")
        .expr_as(Expr::col(("c", "status")), "claim_status")
        .column(("s", "released_at"))
        .expr_as(draft, "draft")
        .column(("c", "lecturer_id"))
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("c", "lecturer_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "delivery_records"),
            "d",
            Expr::col(("d", "session_id")).equals(("s", "id")),
        )
        .join_as(
            JoinType::CrossJoin,
            ("private", "evidence_actor"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::LeftJoin,
            ("public", "course_runs"),
            "run",
            Expr::col(("run", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "dashboard_memberships"),
            "m",
            Expr::col(("m", "organisation_id")).equals(("run", "organisation_id")),
        )
        .and_where(
            Expr::col(("c", "lecturer_id"))
                .equals(("a", "id"))
                .or(Expr::col(("a", "manager")))
                .or(Expr::col(("m", "organisation_id"))
                    .is_not_null()
                    .and(Expr::col(("d", "status")).eq("confirmed"))),
        )
        .take()
}

#[test]
fn evidence_sessions_keep_own_manager_and_confirmed_member_paths() {
    use sea_query::PostgresQueryBuilder;
    let actor = evidence_actor().to_string(PostgresQueryBuilder);
    let sessions = evidence_sessions().to_string(PostgresQueryBuilder);
    assert!(actor.contains("analytics_actor") && actor.contains("courses.manage"));
    assert!(actor.contains("finance") && actor.contains("client"));
    for field in [
        "latest_submission_id",
        "own",
        "manager",
        "teacher",
        "member",
        "claim_status",
        "draft",
        "released_at",
    ] {
        assert!(sessions.contains(field), "missing session fact {field}");
    }
    assert!(sessions.contains("delivery_records") && sessions.contains("confirmed"));
    assert!(sessions.contains("dashboard_memberships"));
    assert!(sessions.contains(r#""c"."id" AS "claim_id""#));
}
