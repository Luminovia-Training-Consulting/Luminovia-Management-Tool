use crate::commands::scalar_field;
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn oversight_failures() -> SelectStatement {
    let confirmed = Expr::col(("u", "email_confirmed_at")).is_not_null();
    let recipient: Expr = Expr::case(
        Expr::col(("p", "active")).and(confirmed.clone()),
        Expr::col(("u", "email")),
    )
    .finally(Expr::val(Option::<String>::None))
    .into();
    Query::select()
        .columns([
            ("d", "id"),
            ("d", "state"),
            ("d", "created_at"),
            ("d", "finished_at"),
            ("d", "error_code"),
            ("n", "kind"),
            ("p", "active"),
        ])
        .expr_as(confirmed, "confirmed")
        .expr_as(recipient, "recipient")
        .expr_as(
            Expr::col(("n", "created_at")).equals(("d", "occurrence_at")),
            "same_occurrence",
        )
        .from_as(("private", "notification_email_outbox"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("public", "notifications"),
            "n",
            Expr::col(("n", "id")).equals(("d", "notification_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("n", "user_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("auth", "users"),
            "u",
            Expr::col(("u", "id")).equals(("p", "id")),
        )
        .and_where(Expr::col(("d", "state")).is_in(["failed", "uncertain"]))
        .and_where(Expr::col(("d", "finished_at")).is_not_null())
        .and_where(scalar_field("oversight_actor", "mail"))
        .and_where(Expr::col(("n", "kind")).is_in([
            "session_reminder",
            "course_preparation_updated",
            "course_question",
            "course_answer",
            "course_resource_shared",
            "course_quiz_published",
            "course_attendance_updated",
            "course_schedule_changed",
            "academy_course_enrolled",
            "course_completion_issued",
            "course_completion_revoked",
        ]))
        .take()
}

pub(super) fn oversight_retries() -> SelectStatement {
    Query::select()
        .column(("r", "outbox_id"))
        .from_as(("private", "course_mail_delivery_retries"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "oversight_failures"),
            "f",
            Expr::col(("f", "id")).equals(("r", "outbox_id")),
        )
        .take()
}

#[test]
fn failure_recipient_requires_an_active_confirmed_user() {
    let sql = oversight_failures().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(r#"(CASE WHEN ("p"."active" AND "u"."email_confirmed_at" IS NOT NULL) THEN "u"."email" ELSE NULL END) AS "recipient""#), "{sql}");
    assert!(sql.contains(r#"LEFT JOIN "auth"."users""#));
    assert!(sql.contains(r#"SELECT "mail" FROM "private"."oversight_actor""#));
}
