//! Typed job and confirmed claim notice projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn one(schema: &'static str, table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .expr(Expr::val(1))
        .from_as((schema, table), alias)
        .take()
}

pub(super) fn notice_jobs() -> SelectStatement {
    let unblocked = Expr::exists(
        one("private", "reader_unblocked_jobs", "u")
            .and_where(Expr::col(("u", "id")).equals(("j", "id")))
            .take(),
    );
    let waiting = Expr::exists(
        one("private", "job_waitlist", "w")
            .and_where(Expr::col(("w", "job_id")).equals(("j", "id")))
            .and_where(Expr::col(("w", "user_id")).eq(crate::commands::uid()))
            .take(),
    );
    Query::select()
        .columns([
            ("j", "id"),
            ("j", "status"),
            ("j", "title"),
            ("j", "course_run_id"),
            ("j", "claim_deadline"),
            ("j", "urgent_reopened_at"),
        ])
        .expr_as(unblocked, "unblocked")
        .expr_as(waiting, "waiting")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_visible_jobs"),
            "v",
            Expr::col(("v", "id")).equals(("j", "id")),
        )
        .take()
}

pub(super) fn notice_job_access() -> SelectStatement {
    Query::select()
        .distinct()
        .expr_as(Expr::col(("n", "resource_id")), "id")
        .from_as(("private", "notice_items"), "n")
        .join_as(
            JoinType::InnerJoin,
            ("private", "reader_unblocked_jobs"),
            "u",
            Expr::col(("u", "id")).equals(("n", "resource_id")),
        )
        .and_where(Expr::col(("n", "kind")).is_in([
            "job_matching",
            "job_reopened",
            "job_waitlist_available",
        ]))
        .take()
}

pub(super) fn notice_claim_facts() -> SelectStatement {
    let visible = Expr::exists(
        one("private", "reader_visible_jobs", "v")
            .and_where(Expr::col(("v", "id")).equals(("c", "job_id")))
            .take(),
    );
    let replaced = Expr::exists(
        one("public", "claim_events", "ev")
            .and_where(Expr::col(("ev", "claim_id")).equals(("c", "id")))
            .and_where(Expr::col(("ev", "event_type")).eq("substituted_out"))
            .take(),
    );
    Query::select()
        .columns([
            ("c", "id"),
            ("c", "job_id"),
            ("j", "title"),
            ("c", "status"),
        ])
        .expr_as(visible, "visible")
        .expr_as(replaced, "replaced")
        .expr_as(Expr::col(("a", "claim_id")), "appeal")
        .columns([("a", "decision"), ("a", "decision_reason")])
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assignment_removal_appeals"),
            "a",
            Expr::col(("a", "claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "lecturer_id")).eq(crate::commands::uid()))
        .take()
}

pub(super) fn notice_sessions() -> SelectStatement {
    Query::select()
        .columns([("s", "id"), ("c", "job_id"), ("c", "title")])
        .from_as(("public", "assignment_sessions"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "notice_claim_facts"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "claim_id"))
                .and(Expr::col(("c", "visible"))),
        )
        .and_where(Expr::col(("c", "status")).eq("confirmed"))
        .and_where(Expr::col(("s", "released_at")).is_null())
        .take()
}

#[test]
fn assignment_notice_queries_preserve_visibility_and_actor_fences() {
    use sea_query::PostgresQueryBuilder;
    let jobs = notice_jobs().to_string(PostgresQueryBuilder);
    let access = notice_job_access().to_string(PostgresQueryBuilder);
    let claims = notice_claim_facts().to_string(PostgresQueryBuilder);
    let sessions = notice_sessions().to_string(PostgresQueryBuilder);
    assert!(jobs.contains("reader_visible_jobs") && jobs.contains("job_waitlist"));
    assert!(jobs.contains("urgent_reopened_at") && jobs.contains("unblocked"));
    assert!(access.contains("DISTINCT") && access.contains("job_waitlist_available"));
    assert!(claims.contains("lecturer_id") && claims.contains("substituted_out"));
    assert!(claims.contains(r#""a"."claim_id" AS "appeal""#));
    assert!(claims.contains("assignment_removal_appeals") && claims.contains("decision_reason"));
    assert!(sessions.contains("notice_claim_facts") && sessions.contains("released_at"));
}
