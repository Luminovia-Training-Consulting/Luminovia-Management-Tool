use super::{column, existence_query};
use crate::commands::{distinct, setting, setting_uuid};
use sea_query::JoinType::LeftJoin;
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

fn key(name: &'static str) -> Expr {
    Expr::from(Func::cust("nullif").arg(setting(name)).arg("")).cast_as("integer")
}
fn actor_attempt(alias: &'static str) -> Expr {
    column(alias, "team_id")
        .equals(("g", "id"))
        .or(column("g", "id")
            .is_null()
            .and(column(alias, "team_id").is_null())
            .and(column(alias, "user_id").equals(("w", "actor"))))
}
fn newer(table: &'static str, record: &'static str, field: &'static str, related: Expr) -> Expr {
    Expr::exists(
        existence_query("private", table, "x")
            .and_where(related)
            .and_where(
                column(record, field)
                    .is_null()
                    .or(column("x", field).gt(column(record, field))),
            )
            .take(),
    )
    .not()
}
pub(super) fn statement() -> SelectStatement {
    let extension_key = key("luminovia.scan_extension");
    let attempt_key = setting_uuid("luminovia.scan_attempt");
    let review_key = key("luminovia.scan_review");
    let allowance_key = key("luminovia.scan_allowance");
    let submitted = existence_query("private", "course_exam_results", "x")
        .and_where(column("x", "run_id").equals(("e", "run_id")))
        .and_where(column("x", "participant_id").equals(("w", "actor")))
        .and_where(column("x", "submitted_at").is_not_null())
        .take();
    let live = existence_query("private", "course_submissions", "t")
        .and_where(column("t", "version_id").equals(("w", "version_id")))
        .and_where(column("t", "withdrawn_at").is_null())
        .take();
    let extension_scope = |alias| {
        column(alias, "assignment_id")
            .equals(("a", "id"))
            .and(column(alias, "user_id").equals(("w", "actor")))
    };
    let review_scope = |alias| {
        column(alias, "attempt_id")
            .equals(("attempt", "id"))
            .and(column(alias, "state").ne("draft"))
    };
    let allowance_scope = |alias| {
        column(alias, "run_id")
            .equals(("e", "run_id"))
            .and(column(alias, "participant_id").equals(("w", "actor")))
    };
    let latest_attempt = Expr::exists(
        existence_query("private", "course_assignment_attempts", "x")
            .and_where(column("x", "assignment_id").equals(("a", "id")))
            .and_where(actor_attempt("x"))
            .and_where(column("attempt", "id").is_null().or(
                Expr::tuple([column("x", "attempt_no"), column("x", "id")]).gt(Expr::tuple([
                    column("attempt", "attempt_no"),
                    column("attempt", "id"),
                ])),
            ))
            .take(),
    )
    .not();
    Query::select()
        .columns([
            ("w", "actor"),
            ("w", "run_id"),
            ("w", "version_id"),
            ("w", "assignment_id"),
            ("w", "is_exam"),
        ])
        .expr_as(column("d", "version"), "assignment_version")
        .expr_as(column("d", "due_at"), "base_due")
        .expr_as(column("d", "max_attempts"), "base_limit")
        .expr_as(column("g", "id"), "team")
        .expr_as(column("g", "due_at"), "team_due")
        .expr_as(column("g", "max_attempts"), "team_limit")
        .expr_as(column("ext", "version"), "extension_version")
        .expr_as(column("ext", "due_at"), "extension")
        .expr_as(column("attempt", "id"), "attempt_id")
        .column(("attempt", "attempt_no"))
        .expr_as(column("review", "version"), "review_version")
        .expr_as(column("review", "state"), "review_state")
        .expr_as(column("e", "version"), "exam_version")
        .columns([
            ("e", "starts_at"),
            ("e", "ends_at"),
            ("e", "published_at"),
            ("settings", "required"),
        ])
        .expr_as(column("allowance", "revision"), "allowance_revision")
        .column(("allowance", "extra_minutes"))
        .expr_as(Expr::exists(submitted), "submitted")
        .column(("general", "enabled"))
        .from_as(("private", "learning_worker_facts"), "w")
        .join_as(
            LeftJoin,
            ("private", "course_assignments"),
            "a",
            column("a", "id")
                .equals(("w", "assignment_id"))
                .and(column("a", "run_id").equals(("w", "run_id"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_definitions"),
            "d",
            column("d", "assignment_id")
                .equals(("a", "id"))
                .and(column("d", "version").equals(("a", "published_version"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_team_members"),
            "m",
            column("m", "assignment_id")
                .equals(("a", "id"))
                .and(column("m", "user_id").equals(("w", "actor"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_teams"),
            "g",
            column("g", "id").equals(("m", "team_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_extensions"),
            "ext",
            extension_scope("ext").and(column("ext", "version").eq(extension_key.clone())),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_attempts"),
            "attempt",
            column("attempt", "assignment_id")
                .equals(("a", "id"))
                .and(actor_attempt("attempt"))
                .and(column("attempt", "id").eq(attempt_key.clone())),
        )
        .join_as(
            LeftJoin,
            ("private", "course_assignment_reviews"),
            "review",
            review_scope("review").and(column("review", "version").eq(review_key.clone())),
        )
        .join_as(
            LeftJoin,
            ("private", "course_timed_exams"),
            "e",
            column("e", "run_id")
                .equals(("w", "run_id"))
                .and(column("w", "is_exam"))
                .and(column("w", "assignment_id").is_null()),
        )
        .join_as(
            LeftJoin,
            ("private", "course_exam_settings"),
            "settings",
            column("settings", "run_id").equals(("e", "run_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_exam_time_revisions"),
            "allowance",
            allowance_scope("allowance")
                .and(column("allowance", "revision").eq(allowance_key.clone())),
        )
        .join_as(
            LeftJoin,
            ("private", "course_submission_settings"),
            "general",
            column("general", "run_id")
                .equals(("w", "run_id"))
                .and(column("w", "is_exam").not())
                .and(column("w", "assignment_id").is_null()),
        )
        .and_where(column("w", "kind").eq("participant_submission"))
        .and_where(column("w", "premium"))
        .and_where(column("w", "verified"))
        .and_where(column("w", "learner"))
        .and_where(distinct(column("ext", "version"), extension_key).not())
        .and_where(distinct(column("attempt", "id"), attempt_key).not())
        .and_where(distinct(column("review", "version"), review_key).not())
        .and_where(distinct(column("allowance", "revision"), allowance_key).not())
        .and_where(newer(
            "course_assignment_extensions",
            "ext",
            "version",
            extension_scope("x"),
        ))
        .and_where(latest_attempt)
        .and_where(newer(
            "course_assignment_reviews",
            "review",
            "version",
            review_scope("x"),
        ))
        .and_where(newer(
            "course_exam_time_revisions",
            "allowance",
            "revision",
            allowance_scope("x"),
        ))
        .and_where(Expr::exists(live))
        .take()
}

#[test]
fn window_pins_keep_null_safe_and_tuple_order_checks() {
    use sea_query::PostgresQueryBuilder;
    let sql = statement().to_string(PostgresQueryBuilder);
    assert_eq!(sql.matches("IS DISTINCT FROM").count(), 4);
    assert!(
        sql.contains(r#"("x"."attempt_no", "x"."id") > ("attempt"."attempt_no", "attempt"."id")"#)
    );
    assert!(sql.contains(r#""t"."withdrawn_at" IS NULL"#));
    let versions = super::window_versions::statement().to_string(PostgresQueryBuilder);
    assert_eq!(
        versions
            .matches(r#""private"."learning_worker_facts""#)
            .count(),
        1
    );
    assert_eq!(versions.matches(" UNION ALL ").count(), 2);
}
