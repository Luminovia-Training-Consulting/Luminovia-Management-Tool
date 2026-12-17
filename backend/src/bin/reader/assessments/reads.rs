use crate::commands::{path, uid};
use sea_query::extension::postgres::{PgBinOper, PgFunc, json_table::Column};
use sea_query::{
    Asterisk, Expr, ExprTrait, Func, FunctionCall, JoinType, Query, SelectStatement, UnionType,
};

fn now() -> Expr {
    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
}
fn exists(q: SelectStatement) -> Expr {
    Expr::exists(q)
}
fn json_table(expr: Expr, ordinal: &'static str, column: &'static str) -> FunctionCall {
    PgFunc::json_table(expr, "strict $[*]")
        .for_ordinality(ordinal)
        .column(
            Column::new(column, "jsonb")
                .path("$")
                .format_json()
                .error_on_error(),
        )
        .error_on_error()
        .build()
}

pub(super) fn assessment_course() -> SelectStatement {
    Query::select()
        .column(Asterisk)
        .from(("private", "materials_course"))
        .and_where(Expr::col("premium"))
        .take()
}
pub(super) fn assessment_questions() -> SelectStatement {
    Query::select()
        .columns([
            ("q", "id"),
            ("q", "created_at"),
            ("q", "body"),
            ("q", "answer"),
            ("q", "version"),
        ])
        .from_as(("private", "course_questions"), "q")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id"))
                .equals(("q", "run_id"))
                .and(Expr::col(("a", "edition")).eq("internal")),
        )
        .take()
}
pub(super) fn assessment_bank() -> SelectStatement {
    Query::select()
        .columns([("h", "id"), ("h", "revision")])
        .expr_as(Expr::col(("h", "author_id")).eq(uid()), "own")
        .columns([
            ("r", "content"),
            ("r", "topic"),
            ("r", "difficulty"),
            ("r", "archived"),
            ("i", "attribution"),
        ])
        .from_as(("private", "course_bank_questions"), "h")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "organisation_id"))
                .equals(("h", "organisation_id"))
                .and(Expr::col(("a", "staff"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_bank_question_revisions"),
            "r",
            Expr::col(("r", "question_id"))
                .equals(("h", "id"))
                .and(Expr::col(("r", "revision")).equals(("h", "revision"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "lms_h5p_question_imports"),
            "i",
            Expr::col(("i", "question_id")).equals(("h", "id")),
        )
        .take()
}
pub(super) fn assessment_sources() -> SelectStatement {
    let source = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_quiz_bank_sources"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quizzes"),
                "q",
                Expr::col(("q", "run_id"))
                    .equals(("s", "run_id"))
                    .and(Expr::col(("q", "version")).equals(("s", "quiz_version"))),
            )
            .and_where(Expr::col(("s", "run_id")).equals(("a", "id")))
            .and_where(Expr::col(("s", "question_id")).equals(("r", "question_id")))
            .and_where(Expr::col(("s", "question_revision")).equals(("r", "revision")))
            .take(),
    );
    Query::select()
        .columns([("r", "question_id"), ("r", "revision"), ("r", "content")])
        .from_as(("private", "course_bank_question_revisions"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_bank_questions"),
            "h",
            Expr::col(("h", "id")).equals(("r", "question_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "organisation_id"))
                .equals(("h", "organisation_id"))
                .and(Expr::col(("a", "staff"))),
        )
        .and_where(
            Expr::col(("r", "revision"))
                .equals(("h", "revision"))
                .and(Expr::col(("r", "archived")).not())
                .or(source),
        )
        .take()
}
pub(super) fn assessment_quiz_slots() -> SelectStatement {
    Query::select()
        .column(("s", "starts_at"))
        .from_as(("private", "assessment_course"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "course_run_id")).equals(("a", "id")),
        )
        .and_where(
            Expr::col(("a", "learner"))
                .and(path().is_in(["/rpc/start_course_quiz_pool", "/rpc/save_course_quiz_draft"])),
        )
        .take()
}
pub(super) fn assessment_quiz_shape_v2() -> SelectStatement {
    let questions = json_table(Expr::col(("v", "questions")), "pos", "item");
    let options = json_table(
        Expr::col(("q", "item")).binary(PgBinOper::GetJsonField, "options"),
        "pos",
        "item",
    );
    Query::select()
        .columns([("v", "version"), ("v", "max_attempts"), ("b", "draw_count")])
        .expr_as(
            Expr::col(("q", "pos")).cast_as("bigint"),
            "question_ordinal",
        )
        .expr_as(Expr::col(("o", "pos")).cast_as("bigint"), "option_ordinal")
        .from_as(("private", "assessment_course"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quizzes"),
            "h",
            Expr::col(("h", "run_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_quiz_versions"),
            "v",
            Expr::col(("v", "run_id")).equals(("h", "run_id")).and(
                Expr::col(("v", "version"))
                    .equals(("h", "version"))
                    .and(Expr::col(("v", "published"))),
            ),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_quiz_pool_blueprints"),
            "b",
            Expr::col(("b", "run_id"))
                .equals(("a", "id"))
                .and(Expr::col(("b", "quiz_version")).equals(("v", "version"))),
        )
        .join_lateral(
            JoinType::InnerJoin,
            Query::select()
                .column(Asterisk)
                .from_function(questions, "q")
                .take(),
            "q",
            Expr::val(true),
        )
        .join_lateral(
            JoinType::LeftJoin,
            Query::select()
                .column(Asterisk)
                .from_function(options, "o")
                .take(),
            "o",
            Expr::val(true),
        )
        .and_where(
            Expr::col(("a", "learner"))
                .and(path().is_in(["/rpc/start_course_quiz_pool", "/rpc/save_course_quiz_draft"])),
        )
        .take()
}
pub(super) fn assessment_accepted() -> SelectStatement {
    Query::select()
        .columns([("t", "quiz_version"), ("t", "passed")])
        .from_as(("private", "course_quiz_attempts"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "learner")).and(Expr::col(("a", "id")).equals(("t", "run_id"))),
        )
        .and_where(Expr::col(("t", "user_id")).eq(uid()))
        .take()
}
pub(super) fn assessment_clock() -> SelectStatement {
    Query::select()
        .columns([
            ("x", "run_id"),
            ("x", "starts_at"),
            ("x", "ends_at"),
            ("x", "published_at"),
            ("s", "required"),
        ])
        .from_as(("private", "course_timed_exams"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_settings"),
            "s",
            Expr::col(("s", "run_id")).equals(("x", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id"))
                .equals(("x", "run_id"))
                .and(Expr::col(("a", "learner"))),
        )
        .take()
}
pub(super) fn assessment_own_allowances() -> SelectStatement {
    Query::select()
        .columns([("t", "revision"), ("t", "extra_minutes")])
        .from_as(("private", "course_exam_time_revisions"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_clock"),
            "a",
            Expr::col(("a", "run_id")).equals(("t", "run_id")),
        )
        .and_where(Expr::col(("t", "participant_id")).eq(uid()))
        .take()
}
pub(super) fn assessment_upload() -> SelectStatement {
    let fence = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "learning_file_fences"), "f")
            .and_where(Expr::col(("f", "id")).equals(("d", "id")))
            .take(),
    );
    Query::select()
        .expr_as(Expr::col(("v", "id")), "id")
        .expr_as(Expr::col(("d", "id")), "document_id")
        .from_as(("private", "assessment_course"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_submissions"),
            "i",
            Expr::col(("i", "run_id"))
                .equals(("a", "id"))
                .and(Expr::col(("i", "is_exam")).and(Expr::col(("i", "withdrawn_at")).is_null())),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("i", "version_id"))
                .and(Expr::col(("v", "uploaded_by")).eq(uid())),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
                .and(Expr::col(("d", "owner_id")).eq(uid())),
        )
        .and_where(Expr::col(("a", "learner")).and(path().eq("/rpc/submit_course_exam")))
        .and_where(Expr::col(("d", "status")).eq("clean"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("v", "sha256")).equals(("i", "expected_sha256")))
        .and_where(fence.not())
        .take()
}
pub(super) fn assessment_text_roster() -> SelectStatement {
    let eligible = Expr::col(("p", "active"))
        .and(exists(
            Query::select()
                .expr(1)
                .from_as(("public", "user_roles"), "u")
                .and_where(Expr::col(("u", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("u", "role")).eq("participant"))
                .take(),
        ))
        .and(exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", "company_participant_memberships"), "m")
                .and_where(Expr::col(("m", "user_id")).equals(("p", "id")))
                .and_where(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
                .and_where(Expr::col(("m", "status")).eq("active"))
                .take(),
        ));
    Query::select()
        .columns([("e", "user_id"), ("p", "display_name"), ("e", "status")])
        .expr_as(eligible, "eligible")
        .from_as(("private", "assessment_course"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "course_enrolments"),
            "e",
            Expr::col(("e", "course_run_id"))
                .equals(("a", "id"))
                .and(Expr::col(("e", "status")).is_in(["enrolled", "completed"])),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("e", "user_id")),
        )
        .and_where(Expr::col(("a", "staff")).or(Expr::col(("e", "user_id")).eq(uid())))
        .take()
}
pub(super) fn assessment_time_history() -> SelectStatement {
    let mut first = Query::select()
        .expr_as(Expr::col(("t", "participant_id")), "learner_id")
        .expr_as(Expr::col(("t", "participant_id")).eq(uid()), "own")
        .expr_as(Expr::val(Option::<i32>::None), "exam_revision")
        .columns([("t", "revision"), ("t", "extra_minutes")])
        .from_as(("private", "course_exam_time_revisions"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id")).equals(("t", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_text_roster"),
            "p",
            Expr::col(("p", "user_id")).equals(("t", "participant_id")),
        )
        .take();
    let second = Query::select()
        .expr_as(Expr::col(("t", "learner_id")), "learner_id")
        .expr_as(Expr::col(("t", "learner_id")).eq(uid()), "own")
        .columns([
            ("t", "exam_revision"),
            ("t", "revision"),
            ("t", "extra_minutes"),
        ])
        .from_as(("private", "course_text_exam_time_revisions"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id")).equals(("t", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_text_roster"),
            "p",
            Expr::col(("p", "user_id")).equals(("t", "learner_id")),
        )
        .take();
    first.union(UnionType::All, second).take()
}
pub(super) fn assessment_text_exams() -> SelectStatement {
    let questions: Expr = Expr::case(
        Expr::col(("a", "staff")).or(now().gte(Expr::col(("v", "opens_at")))),
        Expr::col(("v", "questions")),
    )
    .into();
    Query::select()
        .columns([
            ("v", "revision"),
            ("v", "title"),
            ("v", "opens_at"),
            ("v", "closes_at"),
            ("v", "pass_percent"),
            ("v", "second_reviewer_required"),
            ("v", "published_at"),
        ])
        .expr_as(questions, "questions")
        .from_as(("private", "course_text_exam_versions"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id")).equals(("v", "run_id")),
        )
        .and_where(Expr::col(("a", "staff")).or(Expr::col(("v", "published_at")).is_not_null()))
        .take()
}
pub(super) fn assessment_text_attempts() -> SelectStatement {
    let eligible = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "assessment_text_roster"), "u")
            .and_where(Expr::col(("u", "user_id")).equals(("t", "learner_id")))
            .and_where(Expr::col(("u", "eligible")))
            .take(),
    );
    let learner = Expr::col(("a", "learner"))
        .and(Expr::col(("t", "learner_id")).eq(uid()))
        .and(now().gte(Expr::col(("v", "opens_at"))));
    let staff = Expr::col(("a", "staff"))
        .and(Expr::col(("t", "learner_id")).ne(uid()))
        .and(Expr::col(("t", "submitted_at")).is_not_null())
        .and(Expr::col(("a", "manager")).or(eligible.clone()));
    Query::select()
        .columns([
            ("t", "exam_revision"),
            ("t", "learner_id"),
            ("t", "revision"),
            ("t", "answers"),
            ("t", "submitted_at"),
            ("p", "display_name"),
        ])
        .expr_as(eligible, "eligible")
        .from_as(("private", "course_text_exam_attempts"), "t")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id")).equals(("t", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "profiles"),
            "p",
            Expr::col(("p", "id")).equals(("t", "learner_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_text_exams"),
            "v",
            Expr::col(("v", "revision")).equals(("t", "exam_revision")),
        )
        .and_where(learner.or(staff))
        .take()
}
pub(super) fn assessment_review_versions() -> SelectStatement {
    Query::select()
        .columns([
            ("r", "run_id"),
            ("r", "exam_revision"),
            ("r", "learner_id"),
            ("r", "revision"),
        ])
        .from_as(("private", "course_text_exam_reviews"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_course"),
            "a",
            Expr::col(("a", "id")).equals(("r", "run_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_text_attempts"),
            "t",
            Expr::col(("t", "learner_id"))
                .equals(("r", "learner_id"))
                .and(Expr::col(("t", "exam_revision")).equals(("r", "exam_revision")))
                .and(Expr::col(("t", "submitted_at")).is_not_null()),
        )
        .and_where(
            Expr::col(("a", "staff"))
                .and(Expr::col(("r", "learner_id")).ne(uid()))
                .or(Expr::col(("r", "learner_id"))
                    .eq(uid())
                    .and(Expr::col(("r", "released_at")).is_not_null())),
        )
        .take()
}
pub(super) fn assessment_review_current() -> SelectStatement {
    let newer = exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_text_exam_reviews"), "n")
            .and_where(Expr::col(("n", "run_id")).equals(("r", "run_id")))
            .and_where(Expr::col(("n", "exam_revision")).equals(("r", "exam_revision")))
            .and_where(Expr::col(("n", "learner_id")).equals(("r", "learner_id")))
            .and_where(
                Expr::col(("n", "revision"))
                    .gt(Expr::col(("r", "revision")))
                    .and(
                        Expr::col(("n", "learner_id")).ne(uid()).or(Expr::col((
                            "n",
                            "released_at",
                        ))
                        .is_not_null()),
                    ),
            )
            .take(),
    );
    Query::select()
        .columns([
            ("r", "exam_revision"),
            ("r", "learner_id"),
            ("r", "revision"),
            ("r", "points"),
            ("r", "feedback"),
            ("r", "released_at"),
        ])
        .expr_as(Expr::col(("r", "assessed_by")).eq(uid()), "mine")
        .from_as(("private", "course_text_exam_reviews"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "assessment_review_versions"),
            "v",
            Expr::col(("v", "run_id"))
                .equals(("r", "run_id"))
                .and(Expr::col(("v", "exam_revision")).equals(("r", "exam_revision")))
                .and(Expr::col(("v", "learner_id")).equals(("r", "learner_id")))
                .and(Expr::col(("v", "revision")).equals(("r", "revision"))),
        )
        .and_where(newer.not())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_query::PostgresQueryBuilder;
    #[test]
    fn assessment_reads_keep_internal_key_separate_and_self_scope() {
        let sql = assessment_questions().to_string(PostgresQueryBuilder);
        assert!(sql.contains("edition"));
        assert!(sql.contains("internal"));
        let sql = assessment_text_attempts().to_string(PostgresQueryBuilder);
        assert!(sql.contains("assessment_text_roster"));
        assert!(sql.contains("submitted_at"));
        let sql = assessment_review_current().to_string(PostgresQueryBuilder);
        assert!(sql.contains("revision"));
        assert!(sql.contains("released_at"));
    }
}
