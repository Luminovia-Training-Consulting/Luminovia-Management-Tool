//! Management operations are always narrowed to the actor's training runs.
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};

pub(super) fn training_positions() -> SelectStatement {
    let cover = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "job_claims"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "partial_teaching_replacements"),
            "h",
            Expr::col(("h", "replacement_claim_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "job_id")).equals(("j", "id")))
        .take();
    Query::select()
        .column(("j", "id"))
        .expr_as(Expr::col(("j", "course_run_id")), "run_id")
        .columns([
            ("j", "capacity"),
            ("s", "course_session_id"),
            ("s", "starts_at"),
            ("s", "ends_at"),
        ])
        .expr_as(Expr::exists(cover), "cover")
        .from_as(("public", "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            ("public", "job_sessions"),
            "s",
            Expr::col(("s", "job_id")).equals(("j", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "training_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .and_where(Expr::col(("j", "status")).is_in(["published", "filled"]))
        .take()
}

pub(super) fn training_receipts() -> SelectStatement {
    Query::select()
        .columns([("a", "run_id"), ("a", "issue"), ("a", "fingerprint")])
        .from_as(("private", "training_control_acknowledgements"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "training_runs"),
            "r",
            Expr::col(("r", "id")).equals(("a", "run_id")),
        )
        .and_where(Expr::col(("a", "actor_id")).eq(Func::cust("auth.uid")))
        .take()
}

pub(super) fn training_escalations() -> SelectStatement {
    Query::select()
        .columns([
            ("e", "run_id"),
            ("e", "issue"),
            ("e", "fingerprint"),
            ("t", "id"),
            ("t", "state"),
            ("t", "due_at"),
            ("t", "created_at"),
            ("t", "display_name"),
        ])
        .from_as(("private", "training_control_escalations"), "e")
        .join_as(
            JoinType::InnerJoin,
            ("private", "training_runs"),
            "r",
            Expr::col(("r", "id")).equals(("e", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "work_visible"),
            "t",
            Expr::col(("t", "id"))
                .equals(("e", "task_id"))
                .and(Expr::col(("t", "scope")).eq("operations")),
        )
        .and_where(Expr::col(("t", "state")).is_in(["open", "doing", "done"]))
        .take()
}

pub(super) fn training_overrides() -> SelectStatement {
    Query::select()
        .columns([("s", "run_id"), ("s", "id"), ("o", "config")])
        .from_as(("private", "training_slots"), "s")
        .join_as(
            JoinType::InnerJoin,
            ("private", "training_session_delivery"),
            "o",
            Expr::col(("o", "course_session_id")).equals(("s", "id")),
        )
        .take()
}

#[test]
fn cover_is_correlated_to_the_position_without_multiplying_slots() {
    let sql = training_positions().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("EXISTS(") && sql.contains(r#""c"."job_id" = "j"."id""#));
    assert!(sql.contains("replacement_claim_id") && sql.contains("training_runs"));
}
