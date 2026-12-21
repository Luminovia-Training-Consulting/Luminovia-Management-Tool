use sea_query::JoinType::InnerJoin;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

fn c(alias: &'static str, field: &'static str) -> Expr {
    Expr::col((alias, field))
}
fn recipient_from(
    scope_view: &'static str,
    alias: &'static str,
    field: &'static str,
    kind: &'static str,
) -> SelectStatement {
    Query::select()
        .expr_as(c(alias, field), "user_id")
        .columns([("a", "kind"), ("a", "resource_id")])
        .from_as(("private", scope_view), "a")
        .and_where(c("a", "kind").eq(kind))
        .take()
}
pub(super) fn weighted() -> SelectStatement {
    weighted_from("learning_notice_scope")
}
pub(super) fn weighted_from(scope_view: &'static str) -> SelectStatement {
    recipient_from(scope_view, "t", "user_id", "course_weighted_grade_released")
        .join_as(
            InnerJoin,
            ("private", "course_weighted_releases"),
            "t",
            c("t", "run_id")
                .equals(("a", "run_id"))
                .and(c("t", "user_id").equals(("a", "person")))
                .and(c("t", "revision").equals(("a", "revision")))
                .and(c("t", "released_by").equals(("a", "actor"))),
        )
        .and_where(c("a", "resource_id").equals(("a", "run_id")))
        .take()
}
pub(super) fn exam() -> SelectStatement {
    exam_from("learning_notice_scope")
}
pub(super) fn exam_from(scope_view: &'static str) -> SelectStatement {
    recipient_from(scope_view, "t", "learner_id", "course_text_exam_graded")
        .join_as(
            InnerJoin,
            ("private", "course_text_exam_reviews"),
            "t",
            c("t", "run_id")
                .equals(("a", "run_id"))
                .and(c("t", "learner_id").equals(("a", "person")))
                .and(c("t", "revision").equals(("a", "revision")))
                .and(
                    c("t", "exam_revision")
                        .cast_as("text")
                        .eq(c("a", "qualifier")),
                )
                .and(c("t", "released_by").equals(("a", "actor")))
                .and(c("t", "released_at").is_not_null()),
        )
        .and_where(c("a", "resource_id").equals(("a", "run_id")))
        .take()
}
pub(super) fn enrolled() -> SelectStatement {
    enrolled_from("learning_notice_scope")
}
pub(super) fn enrolled_from(scope_view: &'static str) -> SelectStatement {
    recipient_from(scope_view, "e", "user_id", "academy_course_enrolled")
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            c("e", "course_run_id")
                .equals(("a", "run_id"))
                .and(c("e", "user_id").equals(("a", "person")))
                .and(c("e", "status").eq("enrolled")),
        )
        .and_where(c("a", "resource_id").equals(("a", "run_id")))
        .take()
}
pub(super) fn assigned() -> SelectStatement {
    assigned_from("learning_notice_scope")
}
pub(super) fn assigned_from(scope_view: &'static str) -> SelectStatement {
    recipient_from(scope_view, "e", "user_id", "course_assignment_published")
        .join_as(
            InnerJoin,
            ("private", "course_assignments"),
            "t",
            c("t", "run_id")
                .equals(("a", "run_id"))
                .and(c("t", "id").equals(("a", "resource_id")))
                .and(c("t", "id").equals(("a", "row_id")))
                .and(c("t", "published_version").is_not_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            c("r", "id")
                .equals(("a", "run_id"))
                .and(c("r", "archived_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "course_enrolments"),
            "e",
            c("e", "course_run_id")
                .equals(("a", "run_id"))
                .and(c("e", "status").eq("enrolled"))
                .and(c("e", "user_id").ne(c("a", "actor"))),
        )
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            c("p", "id").equals(("e", "user_id")).and(c("p", "active")),
        )
        .join_as(
            InnerJoin,
            ("public", "user_roles"),
            "u",
            c("u", "user_id")
                .equals(("e", "user_id"))
                .and(c("u", "role").eq("participant")),
        )
        .join_as(
            InnerJoin,
            ("auth", "users"),
            "account",
            c("account", "id")
                .equals(("e", "user_id"))
                .and(c("account", "email_confirmed_at").is_not_null()),
        )
        .join_as(
            InnerJoin,
            ("private", "notification_preferences"),
            "pref",
            c("pref", "user_id")
                .equals(("e", "user_id"))
                .and(c("pref", "job_updates")),
        )
        .join_as(
            InnerJoin,
            ("private", "company_participant_memberships"),
            "m",
            c("m", "user_id")
                .equals(("e", "user_id"))
                .and(c("m", "organisation_id").equals(("r", "organisation_id")))
                .and(c("m", "status").eq("active")),
        )
        .take()
}
