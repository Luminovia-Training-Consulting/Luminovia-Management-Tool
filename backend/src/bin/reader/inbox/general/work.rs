//! Work and delivery notification facts.
use super::permission;
use sea_query::{
    Expr, ExprTrait,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
};

pub(super) fn notice_tasks() -> SelectStatement {
    let escalation = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "training_control_escalations"), "x")
            .and_where(Expr::col(("x", "task_id")).equals(("t", "id")))
            .take(),
    );
    Query::select()
        .columns([("t", "id"), ("t", "title")])
        .expr_as(escalation, "escalation")
        .from_as(("private", "work_visible"), "t")
        .take()
}

pub(super) fn notice_preparation() -> SelectStatement {
    Query::select()
        .columns([("t", "id"), ("t", "course_run_id"), ("t", "title")])
        .from_as(("private", "course_readiness_tasks"), "t")
        .join_as(
            InnerJoin,
            ("private", "readiness_runs"),
            "r",
            Expr::col(("r", "id")).equals(("t", "course_run_id")),
        )
        .and_where(Expr::col(("t", "archived_at")).is_null())
        .and_where(Expr::col(("t", "responsible_user_id")).eq(crate::commands::uid()))
        .take()
}

pub(super) fn notice_timesheets() -> SelectStatement {
    Query::select()
        .columns([
            ("t", "id"),
            ("j", "title"),
            ("t", "starts_at"),
            ("p", "time_zone"),
        ])
        .from_as(("private", "teaching_timesheets"), "t")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("t", "session_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).eq(crate::commands::uid()),
        )
        .and_where(
            Expr::col(("t", "lecturer_id"))
                .equals(("p", "id"))
                .or(permission("finance.manage")),
        )
        .take()
}

pub(super) fn notice_delivery() -> SelectStatement {
    let grants = Query::select()
        .expr(1)
        .from(("private", "reader_grants"))
        .and_where(Expr::col("permission").is_in(["courses.manage", "finance.manage"]))
        .take();
    Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("s", "id")), "session_id")
        .expr_as(Expr::col(("j", "title")), "title")
        .from_as(("private", "delivery_events"), "e")
        .join_as(
            InnerJoin,
            ("public", "assignment_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("e", "session_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "job_claims"),
            "c",
            Expr::col(("c", "id")).equals(("s", "claim_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "jobs"),
            "j",
            Expr::col(("j", "id")).equals(("c", "job_id")),
        )
        .join_as(
            LeftJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("j", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "delivery_records"),
            "d",
            Expr::col(("d", "session_id")).equals(("s", "id")),
        )
        .and_where(
            Expr::col(("c", "lecturer_id"))
                .eq(crate::commands::uid())
                .or(Expr::exists(grants))
                .or(Expr::col(("d", "status")).eq("confirmed").and(Expr::exists(
                    Query::select()
                        .expr(1)
                        .from_as(("private", "notice_contacts"), "m")
                        .and_where(
                            Expr::col(("m", "organisation_id")).equals(("r", "organisation_id")),
                        )
                        .take(),
                ))),
        )
        .take()
}

#[test]
fn work_notifications_keep_actor_and_delivery_scope() {
    use sea_query::PostgresQueryBuilder;
    let tasks = notice_tasks().to_string(PostgresQueryBuilder);
    let preparation = notice_preparation().to_string(PostgresQueryBuilder);
    let timesheets = notice_timesheets().to_string(PostgresQueryBuilder);
    let delivery = notice_delivery().to_string(PostgresQueryBuilder);
    assert!(tasks.contains("training_control_escalations"));
    assert!(preparation.contains("responsible_user_id"));
    assert!(preparation.contains(r#""archived_at" IS NULL"#));
    assert!(timesheets.contains("finance.manage"));
    assert!(delivery.contains("courses.manage"));
    assert!(delivery.contains("finance.manage"));
    assert!(delivery.contains("notice_contacts"));
    assert!(delivery.contains(r#""s"."id" AS "session_id""#));
    assert!(delivery.contains("confirmed"));
}
