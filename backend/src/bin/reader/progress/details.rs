use crate::commands::scalar_field;
use sea_query::JoinType::{InnerJoin, LeftJoin};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn context() -> SelectStatement {
    Query::select()
        .from_as(("private", "progress_context"), "c")
        .take()
}
fn completion_route() -> Expr {
    Expr::col(("c", "route")).eq("/rpc/course_completion_status")
}
fn policy_route() -> Expr {
    Expr::col(("c", "route")).is_in([
        "/rpc/course_completion_policy",
        "/rpc/course_completion_policy_action",
    ])
}
pub(super) fn progress_sessions() -> SelectStatement {
    context()
        .columns([("s", "id"), ("s", "starts_at"), ("s", "ends_at")])
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("c", "id")),
        )
        .take()
}
pub(super) fn progress_marks() -> SelectStatement {
    Query::select()
        .expr_as(Expr::col(("s", "id")), "session_id")
        .columns([
            ("s", "ends_at"),
            ("m", "user_id"),
            ("a", "state"),
            ("a", "register_status"),
            ("a", "minutes"),
            ("a", "updated_at"),
        ])
        .from_as(("private", "progress_sessions"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_attendance"),
            "a",
            Expr::col(("a", "session_id")).equals(("s", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "progress_members"),
            "m",
            Expr::col(("m", "user_id")).equals(("a", "user_id")),
        )
        .take()
}
pub(super) fn progress_scores() -> SelectStatement {
    let sessions = Query::select()
        .expr(1)
        .from(("private", "progress_sessions"))
        .take();
    let pending = sessions
        .clone()
        .and_where(Expr::col("ends_at").gte(Func::cust("statement_timestamp")))
        .take();
    context()
        .columns([("e", "subject_id"), ("e", "score")])
        .join_as(
            InnerJoin,
            ("private", "course_evaluations"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("e", "subject_kind")).eq("lecturer")),
        )
        .and_where(Expr::col(("c", "premium")))
        .and_where(Expr::col(("c", "internal")))
        .and_where(Expr::col(("c", "manager")).or(Expr::col(("c", "client"))))
        .and_where(Expr::col(("c", "route")).is_in([
            "/rpc/course_statistics",
            "/rpc/course_statistics_with_attendance_filter",
        ]))
        .and_where(Expr::exists(sessions))
        .and_where(Expr::exists(pending).not())
        .take()
}
pub(super) fn progress_policies() -> SelectStatement {
    context()
        .column(("p", sea_query::Asterisk))
        .join_as(
            InnerJoin,
            ("private", "course_completion_policies"),
            "p",
            Expr::col(("p", "run_id")).equals(("c", "id")),
        )
        .and_where(policy_route().or(completion_route().and(
            Expr::col(("p", "version")).eq(scalar_field("progress_subject", "policy_version")),
        )))
        .take()
}
pub(super) fn progress_assignments() -> SelectStatement {
    context()
        .columns([("a", "id"), ("d", "title")])
        .join_as(
            InnerJoin,
            ("private", "course_assignments"),
            "a",
            Expr::col(("a", "run_id")).equals(("c", "id")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_assignment_definitions"),
            "d",
            Expr::col(("d", "assignment_id"))
                .equals(("a", "id"))
                .and(Expr::col(("d", "version")).equals(("a", "published_version"))),
        )
        .and_where(
            policy_route().or(completion_route().and(
                Expr::col(("a", "id")).in_subquery(
                    Query::select()
                        .column("assignment_id")
                        .from(("private", "progress_policies"))
                        .take(),
                ),
            )),
        )
        .take()
}
pub(super) fn progress_framework() -> SelectStatement {
    let pinned = Expr::col(("p", "revision")).in_subquery(
        Query::select()
            .column("competency_pin")
            .from(("private", "progress_policies"))
            .take(),
    );
    context()
        .column(("p", "revision"))
        .expr_as(
            Expr::case(
                Expr::col(("c", "route"))
                    .ne("/rpc/course_completion_status")
                    .or(pinned),
                Expr::col(("d", "content")),
            ),
            "content",
        )
        .join_as(
            InnerJoin,
            ("private", "lms_course_competency_pins"),
            "p",
            Expr::col(("p", "run_id")).equals(("c", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "lms_competency_frameworks"),
            "h",
            Expr::col(("h", "id"))
                .equals(("p", "framework_id"))
                .and(Expr::col(("h", "organisation_id")).equals(("c", "organisation_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "lms_competency_framework_revisions"),
            "d",
            Expr::col(("d", "framework_id"))
                .equals(("h", "id"))
                .and(Expr::col(("d", "revision")).equals(("p", "framework_revision"))),
        )
        .and_where(policy_route().or(completion_route()))
        .take()
}
pub(super) fn progress_certificates() -> SelectStatement {
    Query::select()
        .columns([("t", "user_id"), ("t", "revoked_at")])
        .from_as(("private", "progress_subject"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_completion_records"),
            "t",
            Expr::col(("t", "run_id"))
                .equals(("s", "run_id"))
                .and(Expr::col(("t", "user_id")).equals(("s", "user_id"))),
        )
        .take()
}
pub(super) fn progress_decisions() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "policy_version"),
            ("d", "revision"),
            ("d", "requirement"),
            ("d", "accepted"),
        ])
        .from_as(("private", "progress_subject"), "s")
        .join_as(
            InnerJoin,
            ("private", "course_completion_verifications"),
            "d",
            Expr::col(("d", "run_id"))
                .equals(("s", "run_id"))
                .and(Expr::col(("d", "user_id")).equals(("s", "user_id")))
                .and(Expr::col(("d", "policy_version")).equals(("s", "policy_version"))),
        )
        .take()
}
