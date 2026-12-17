use crate::commands::{optional_setting, path, setting, setting_uuid, uid};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::{PgBinOper, PgFunc, json_table::Column},
};

fn c(name: &'static str) -> Expr {
    Expr::col(("c", name))
}
fn q(name: &'static str) -> Expr {
    Expr::col(("q", name))
}
fn exam() -> SelectStatement {
    Query::select()
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("private", "course_exam_settings"),
            "s",
            Expr::col(("s", "run_id"))
                .eq(c("id"))
                .and(Expr::col(("s", "required"))),
        )
        .join_as(
            InnerJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id"))
                .eq(c("id"))
                .and(Expr::col(("t", "published_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("private", "course_exam_time_revisions"),
            "allowance",
            Expr::col(("allowance", "run_id"))
                .eq(c("id"))
                .and(Expr::col(("allowance", "participant_id")).eq(uid())),
        )
        .and_where(c("learner"))
        .and_where(c("premium"))
        .and_where(Expr::col(("t", "starts_at")).lte(Func::cust("pg_catalog.statement_timestamp")))
        .take()
}

pub(super) fn ws_exam_revisions() -> SelectStatement {
    exam().column(("allowance", "revision")).take()
}
pub(super) fn ws_exam_window() -> SelectStatement {
    let newer = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_exam_time_revisions"), "newer")
            .and_where(Expr::col(("newer", "run_id")).eq(c("id")))
            .and_where(Expr::col(("newer", "participant_id")).eq(uid()))
            .and_where(Expr::col(("newer", "revision")).gt(Expr::col(("allowance", "revision"))))
            .take(),
    );
    exam()
        .column(("c", "id"))
        .expr_as(uid(), "actor")
        .columns([
            ("t", "version"),
            ("t", "ends_at"),
            ("allowance", "revision"),
        ])
        .expr_as(
            Expr::col(("allowance", "extra_minutes")).cast_as("integer"),
            "extra_minutes",
        )
        .and_where(
            Expr::col(("allowance", "revision"))
                .eq(optional_setting("luminovia.exam_revision").cast_as("integer")),
        )
        .and_where(newer.not())
        .and_where(Expr::col(("allowance", "extra_minutes")).gt(0))
        .take()
}

pub(super) fn reader_ws_quiz() -> SelectStatement {
    Query::select()
        .columns([
            ("q", "run_id"),
            ("q", "version"),
            ("v", "questions"),
            ("v", "published"),
            ("v", "pass_percent"),
            ("v", "max_attempts"),
            ("c", "staff"),
            ("c", "learner"),
            ("p", "draw_count"),
        ])
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("private", "course_quizzes"),
            "q",
            q("run_id").eq(c("id")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .eq(q("run_id"))
                .and(Expr::col(("v", "version")).eq(q("version"))),
        )
        .join_as(
            LeftJoin,
            ("private", "course_quiz_pool_blueprints"),
            "p",
            Expr::col(("p", "run_id"))
                .eq(q("run_id"))
                .and(Expr::col(("p", "quiz_version")).eq(q("version"))),
        )
        .and_where(c("premium"))
        .and_where(c("staff").or(Expr::col(("v", "published"))))
        .take()
}

fn quiz_owner(table: &'static str, alias: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", "reader_ws_quiz"), "q")
        .join_as(
            InnerJoin,
            ("private", table),
            alias,
            Expr::col((alias, "run_id"))
                .eq(q("run_id"))
                .and(Expr::col((alias, "quiz_version")).eq(q("version"))),
        )
        .and_where(Expr::col((alias, "user_id")).eq(uid()))
        .take()
}

pub(super) fn ws_pending_draws() -> SelectStatement {
    let attempted = Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", "course_quiz_attempts"), "a")
            .and_where(Expr::col(("a", "user_id")).eq(uid()))
            .and_where(Expr::col(("a", "request_id")).equals(("d", "request_id")))
            .take(),
    );
    quiz_owner("course_quiz_pool_draws", "d")
        .columns([
            ("d", "request_id"),
            ("d", "positions"),
            ("d", "attempt_number"),
        ])
        .and_where(q("learner"))
        .and_where(attempted.not())
        .take()
}

pub(super) fn ws_quiz_settings() -> SelectStatement {
    Query::select()
        .columns([
            ("q", "version"),
            ("q", "published"),
            ("q", "pass_percent"),
            ("q", "max_attempts"),
            ("q", "draw_count"),
        ])
        .from_as(("private", "reader_ws_quiz"), "q")
        .take()
}

pub(super) fn ws_quiz_attempt_facts() -> SelectStatement {
    quiz_owner("course_quiz_attempts", "a")
        .columns([
            ("a", "score"),
            ("a", "passed"),
            ("a", "created_at"),
            ("a", "id"),
        ])
        .take()
}

pub(super) fn ws_draft() -> SelectStatement {
    quiz_owner("course_quiz_answer_drafts", "d")
        .columns([("d", "request_id"), ("d", "revision"), ("d", "answers")])
        .and_where(q("learner"))
        .and_where(q("staff").not())
        .take()
}

pub(super) fn ws_prompt_facts_v2() -> SelectStatement {
    let items = PgFunc::json_table(q("questions"), "strict $[*]")
        .for_ordinality("ord")
        .column(
            Column::new("body", "jsonb")
                .path("$")
                .format_json()
                .error_on_error(),
        )
        .error_on_error()
        .build();
    let items = Query::select()
        .column(("x", "body"))
        .expr_as(Expr::col(("x", "ord")).cast_as("bigint"), "ord")
        .from_function(items, "x")
        .take();
    let body = |key| Expr::col(("item", "body")).binary(PgBinOper::GetJsonField, key);
    let pos = || Expr::col(("item", "ord")).sub(1);
    let staff = Query::select()
        .expr_as(body("correct"), "correct")
        .column(("s", "question_id"))
        .expr_as(Expr::col(("s", "question_revision")), "revision")
        .and_where(q("staff"))
        .take();
    Query::select()
        .expr_as(body("prompt"), "prompt")
        .expr_as(body("options"), "options")
        .columns([
            ("staff", "correct"),
            ("staff", "question_id"),
            ("staff", "revision"),
        ])
        .expr_as(Expr::col(("h", "attribution")), "h5p_attribution")
        .expr_as(Expr::col(("item", "ord")), "position")
        .expr_as(Expr::col(("d", "request_id")), "draw_id")
        .from_as(("private", "reader_ws_quiz"), "q")
        .join_lateral(InnerJoin, items, "item", Expr::val(true))
        .join_as(
            LeftJoin,
            ("private", "ws_pending_draws"),
            "d",
            q("learner")
                .and(q("staff").not())
                .and(q("draw_count").is_not_null()),
        )
        .join_as(
            LeftJoin,
            ("private", "course_quiz_bank_sources"),
            "s",
            Expr::col(("s", "run_id"))
                .eq(q("run_id"))
                .and(Expr::col(("s", "quiz_version")).eq(q("version")))
                .and(Expr::col(("s", "position")).eq(pos())),
        )
        .join_as(
            LeftJoin,
            ("private", "lms_h5p_question_imports"),
            "h",
            Expr::col(("h", "question_id")).equals(("s", "question_id")),
        )
        .join_lateral(LeftJoin, staff, "staff", Expr::val(true))
        .and_where(
            q("staff")
                .or(q("draw_count").is_null())
                .or(q("learner").and(pos().eq(PgFunc::any(Expr::col(("d", "positions")))))),
        )
        .take()
}

pub(super) fn ws_writer() -> SelectStatement {
    let operation = setting("luminovia.ws_action");
    Query::select()
        .column(("c", Asterisk))
        .expr_as(uid(), "actor")
        .column(("p", "display_name"))
        .expr_as(setting_uuid("luminovia.ws_user"), "subject")
        .expr_as(setting_uuid("luminovia.ws_session"), "session_key")
        .expr_as(setting_uuid("luminovia.ws_version"), "version_key")
        .expr_as(operation.clone(), "operation")
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id"))
                .eq(uid())
                .and(Expr::col(("p", "active"))),
        )
        .and_where(c("standard"))
        .and_where(
            c("internal")
                .and(path().eq("/rpc/course_workspace_action"))
                .or(c("internal")
                    .not()
                    .and(c("writable"))
                    .and(path().eq("/rpc/academy_learning_action"))
                    .and(operation.is_in([
                        "preparation_create",
                        "preparation_toggle",
                        "resource_acknowledge",
                        "feedback",
                        "notebook",
                        "gradebook_policy",
                        "gradebook_publish",
                        "gradebook_correct",
                        "quiz_attempt",
                        "quiz_config",
                        "completion_issue",
                        "completion_revoke",
                    ]))),
        )
        .take()
}

pub(super) fn ws_scoring() -> SelectStatement {
    let pin = luminovia_backend::invoice_repository::workspace_scoring_signature();
    let exact =
        crate::statement_digest::signature_hash(Func::cust("pg_catalog.current_query").into()).eq(
            luminovia_backend::invoice_repository::activity_fingerprint(pin),
        );
    Query::select()
        .column(("q", "questions"))
        .from_as(("private", "reader_ws_quiz"), "q")
        .join_as(
            InnerJoin,
            ("private", "ws_writer"),
            "w",
            Expr::col(("w", "id")).eq(q("run_id")),
        )
        .and_where(Expr::col(("w", "operation")).eq("quiz_attempt"))
        .and_where(q("learner"))
        .and_where(q("published"))
        .and_where(exact)
        .take()
}

pub(super) fn ws_grade_attempts() -> SelectStatement {
    Query::select()
        .columns([
            ("a", "id"),
            ("a", "score"),
            ("a", "passed"),
            ("a", "quiz_version"),
            ("a", "created_at"),
        ])
        .from_as(("private", "ws_writer"), "w")
        .join_as(
            InnerJoin,
            ("private", "reader_ws_quiz"),
            "q",
            q("run_id").equals(("w", "id")).and(q("published")),
        )
        .join_as(
            InnerJoin,
            ("private", "course_quiz_attempts"),
            "a",
            Expr::col(("a", "user_id"))
                .equals(("w", "subject"))
                .and(Expr::col(("a", "quiz_version")).eq(q("version")))
                .and(Expr::col(("a", "run_id")).equals(("w", "id"))),
        )
        .and_where(Expr::col(("w", "staff")))
        .and_where(Expr::col(("w", "operation")).eq("gradebook_publish"))
        .take()
}

#[test]
fn prompts_preserve_ordinals_and_staff_only_answers() {
    let sql = ws_prompt_facts_v2().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains("FOR ORDINALITY"));
    assert!(sql.contains(r#"WHERE "q"."staff") AS "staff""#));
    assert!(sql.contains("ANY"));
}

#[test]
fn scoring_requires_the_live_dao_query_and_a_published_learner_quiz() {
    use luminovia_backend::invoice_repository::{
        activity_fingerprint, workspace_scoring_signature,
    };
    let sql = ws_scoring().to_string(sea_query::PostgresQueryBuilder);
    assert!(sql.contains(&activity_fingerprint(workspace_scoring_signature())));
    assert!(sql.contains("pg_catalog.current_query()"));
    assert!(sql.contains(r#""q"."learner""#));
    assert!(sql.contains(r#""q"."published""#));
    assert!(sql.contains("quiz_attempt"));
}
