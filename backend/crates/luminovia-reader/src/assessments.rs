//! An answer key is never part of a learner projection. The quiz draft
//! validator needs only option counts and the actor's current draw.
use super::Projection;
mod reads {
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
                Expr::col(("a", "learner")).and(
                    path().is_in(["/rpc/start_course_quiz_pool", "/rpc/save_course_quiz_draft"]),
                ),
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
                Expr::col(("a", "learner")).and(
                    path().is_in(["/rpc/start_course_quiz_pool", "/rpc/save_course_quiz_draft"]),
                ),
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
                Expr::col(("i", "run_id")).equals(("a", "id")).and(
                    Expr::col(("i", "is_exam")).and(Expr::col(("i", "withdrawn_at")).is_null()),
                ),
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
}
mod write {
    use crate::commands::{Commands, filtered_member, member, path, scalar_field, uid};
    use sea_query::{Expr, ExprTrait, Query};
    use std::io::{self, Write};
    const COURSE: &str = "assessment_course";
    const BANK: &str = "/rpc/course_question_bank_action";
    const POOL: &str = "/rpc/start_course_quiz_pool";
    const DRAFT: &str = "/rpc/save_course_quiz_draft";
    const SUBMIT: &str = "/rpc/submit_course_exam";
    const TEXT: &str = "/rpc/course_text_exam_action";

    pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        locks(c)?;
        bank(c)?;
        own(c)?;
        exam(c)?;
        written(c)
    }
    fn col(k: &'static str) -> Expr {
        Expr::col(k)
    }
    fn actor(k: &'static str) -> Expr {
        col(k).eq(uid())
    }
    fn writable(filter: Expr) -> Expr {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("private", COURSE))
                .and_where(col("writable"))
                .and_where(filter)
                .take(),
        )
    }
    fn org() -> Expr {
        member("organisation_id", COURSE, "organisation_id")
    }
    fn course(k: &'static str) -> Expr {
        member(k, COURSE, "id")
    }
    fn role(filter: Expr) -> Expr {
        filtered_member("run_id", COURSE, "id", filter)
    }
    fn learner(k: &'static str) -> Expr {
        actor(k).and(role(col("learner").and(col("writable"))))
    }
    fn confirmed() -> Expr {
        actor("lecturer_id").and(col("status").eq("confirmed"))
    }
    fn enrolled() -> Expr {
        col("status").is_in(["enrolled", "completed"])
    }
    fn subject() -> Expr {
        member("user_id", "assess_text_subjects", "id")
    }
    fn reviewer() -> Expr {
        col("learner_id").ne(uid()).and(role(col("staff")))
    }
    fn audit() -> Expr {
        let exam = course("resource_id").and(
            col("action")
                .eq("course_exam.submitted")
                .or(col("action").like("course.text_exam.%")),
        );
        let question = member("resource_id", "assessment_bank", "id").and(col("action").is_in([
            "course.question_bank.save",
            "course.question_bank.set_archived",
        ]));
        actor("actor_id").and(exam.or(question))
    }
    fn locks(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assess_lock_",
            writable(Expr::val(true)).and(path().is_in([
                "/rpc/course_h5p_question_import",
                "/rpc/course_h5p_collection_import",
                "/rpc/report_course_xapi_delivery",
                BANK,
                POOL,
                DRAFT,
                SUBMIT,
                TEXT,
            ])),
            &[
                (
                    "installation",
                    "singleton",
                    "private.installation_identity",
                    col("singleton"),
                    "select,update(singleton)",
                ),
                (
                    "run",
                    "id",
                    "public.course_runs",
                    course("id"),
                    "select,update(id)",
                ),
                (
                    "platform",
                    "enabled",
                    "private.platform_lms_settings",
                    col("enabled"),
                    "select,update(enabled)",
                ),
                (
                    "company",
                    "id",
                    "public.organisations",
                    member("id", COURSE, "organisation_id"),
                    "select,update(id)",
                ),
                (
                    "premium",
                    "organisation_id",
                    "private.company_premium_settings",
                    org().and(col("enabled")).and(col("activation")),
                    "select,update(organisation_id)",
                ),
                (
                    "account",
                    "id",
                    "auth.users",
                    actor("id").and(col("email_confirmed_at").is_not_null()),
                    "select,update(id)",
                ),
                (
                    "profile",
                    "id",
                    "public.profiles",
                    actor("id").and(col("active")),
                    "select,update(id)",
                ),
                (
                    "roles",
                    "user_id,role",
                    "public.user_roles",
                    actor("user_id"),
                    "select,update(user_id)",
                ),
                (
                    "learners",
                    "user_id",
                    "private.company_participant_memberships",
                    actor("user_id").and(col("status").eq("active")).and(org()),
                    "select,update(user_id)",
                ),
                (
                    "jobs",
                    "id",
                    "public.jobs",
                    course("course_run_id").and(
                        col("id").in_subquery(
                            Query::select()
                                .column("job_id")
                                .from(("public", "job_claims"))
                                .and_where(confirmed())
                                .take(),
                        ),
                    ),
                    "select,update(id)",
                ),
                (
                    "claims",
                    "id",
                    "public.job_claims",
                    confirmed().and(member("job_id", "assess_lock_jobs", "id")),
                    "select,update(id)",
                ),
                (
                    "enrolled",
                    "user_id,status",
                    "public.course_enrolments",
                    actor("user_id").and(enrolled()).and(filtered_member(
                        "course_run_id",
                        COURSE,
                        "id",
                        col("learner"),
                    )),
                    "select,update(user_id)",
                ),
                (
                    "audit",
                    "actor_id,action,resource_id,details",
                    "public.audit_events",
                    audit(),
                    "insert",
                ),
            ],
        )
    }
    fn bank(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assess_bank_",
            path().eq(BANK).and(writable(col("staff"))),
            &[
                (
                    "head",
                    "id,organisation_id,author_id,revision",
                    "private.course_bank_questions",
                    org().and(actor("author_id").or(scalar_field(COURSE, "manager"))),
                    "select,insert,update(revision)",
                ),
                (
                    "source",
                    "id",
                    "private.course_bank_questions",
                    org(),
                    "select,update(id)",
                ),
                (
                    "items",
                    "question_id,revision,content,topic,difficulty,archived,created_by",
                    "private.course_bank_question_revisions",
                    actor("created_by").and(member("question_id", "assess_bank_head", "id")),
                    "insert",
                ),
                (
                    "quiz",
                    "run_id,version",
                    "private.course_quizzes",
                    course("run_id"),
                    "select,insert,update(version)",
                ),
                (
                    "versions",
                    "run_id,version,questions,pass_percent,max_attempts,published",
                    "private.course_quiz_versions",
                    course("run_id"),
                    "insert",
                ),
                (
                    "links",
                    "run_id,quiz_version,position,question_id,question_revision",
                    "private.course_quiz_bank_sources",
                    course("run_id").and(member("question_id", "assess_bank_source", "id")),
                    "insert",
                ),
                (
                    "pool",
                    "run_id,quiz_version,draw_count",
                    "private.course_quiz_pool_blueprints",
                    course("run_id"),
                    "insert",
                ),
            ],
        )
    }
    fn own(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assess_own_",
            path().is_in([POOL, DRAFT]),
            &[
                (
                    "draw",
                    "run_id,quiz_version,user_id,attempt_number,request_id,positions",
                    "private.course_quiz_pool_draws",
                    learner("user_id"),
                    "select,insert(run_id,quiz_version,user_id,attempt_number,positions)",
                ),
                (
                    "draft",
                    concat!(
                        "run_id,quiz_version,user_id,attempt_number,",
                        "revision,request_id,answers",
                    ),
                    "private.course_quiz_answer_drafts",
                    learner("user_id"),
                    "select,insert,update(revision,answers)",
                ),
            ],
        )
    }
    fn exam(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assess_exam_",
            path().eq(SUBMIT),
            &[
                (
                    "doc",
                    "id",
                    "public.documents",
                    member("id", "assessment_upload", "document_id"),
                    "select,update(id)",
                ),
                (
                    "file",
                    "id",
                    "public.document_versions",
                    member("id", "assessment_upload", "id"),
                    "select,update(id)",
                ),
                (
                    "results",
                    "run_id,participant_id,submitted_version_id,submitted_at",
                    "private.course_exam_results",
                    learner("participant_id"),
                    "select,insert",
                ),
            ],
        )
    }
    fn written(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
        c.install_built(
            "assess_text_",
            path().eq(TEXT).and(writable(Expr::val(true))),
            &[
                (
                    "papers",
                    concat!(
                        "run_id,revision,title,opens_at,closes_at,",
                        "pass_percent,questions,second_reviewer_required,",
                        "published_at",
                    ),
                    "private.course_text_exam_versions",
                    role(col("manager").or(col("teacher").and(col("edition").eq("internal")))),
                    "select,insert,update(published_at)",
                ),
                (
                    "attempt",
                    "run_id,exam_revision,learner_id,revision,answers,submitted_at",
                    "private.course_text_exam_attempts",
                    actor("learner_id").and(role(col("learner"))),
                    "select,insert,update(revision,answers,submitted_at)",
                ),
                (
                    "subjects",
                    "id",
                    "public.profiles",
                    filtered_member("id", "assessment_text_roster", "user_id", col("eligible"))
                        .and(scalar_field(COURSE, "staff")),
                    "select,update(id)",
                ),
                (
                    "participant",
                    "user_id",
                    "public.user_roles",
                    subject().and(col("role").eq("participant")),
                    "select,update(user_id)",
                ),
                (
                    "member",
                    "user_id",
                    "private.company_participant_memberships",
                    subject().and(col("status").eq("active")).and(org()),
                    "select,update(user_id)",
                ),
                (
                    "course",
                    "user_id,status",
                    "public.course_enrolments",
                    subject().and(course("course_run_id")).and(enrolled()),
                    "select,update(user_id)",
                ),
                (
                    "time",
                    "run_id,exam_revision,learner_id,revision,extra_minutes",
                    "private.course_text_exam_time_revisions",
                    role(col("manager")).and(filtered_member(
                        "learner_id",
                        "assess_text_course",
                        "user_id",
                        col("status").eq("enrolled"),
                    )),
                    "insert",
                ),
                (
                    "submitted",
                    "learner_id,exam_revision",
                    "private.course_text_exam_attempts",
                    reviewer().and(col("submitted_at").is_not_null()),
                    "select,update(learner_id)",
                ),
                (
                    "review",
                    concat!(
                        "run_id,exam_revision,learner_id,revision,points,",
                        "feedback,assessed_by,released_at,released_by",
                    ),
                    "private.course_text_exam_reviews",
                    reviewer().and(
                        Expr::tuple([col("learner_id"), col("exam_revision")]).in_subquery(
                            Query::select()
                                .columns(["learner_id", "exam_revision"])
                                .from(("private", "assess_text_submitted"))
                                .take(),
                        ),
                    ),
                    "select,insert,update(released_at,released_by)",
                ),
            ],
        )
    }
}
pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("assessment_course", reads::assessment_course()),
    built_view!("assessment_questions", reads::assessment_questions()),
    built_view!("assessment_bank", reads::assessment_bank()),
    built_view!("assessment_sources", reads::assessment_sources()),
    built_view!("assessment_quiz_slots", reads::assessment_quiz_slots()),
    built_view!(
        "assessment_quiz_shape_v2",
        reads::assessment_quiz_shape_v2()
    ),
    built_view!("assessment_accepted", reads::assessment_accepted()),
    built_view!("assessment_clock", reads::assessment_clock()),
    built_view!(
        "assessment_own_allowances",
        reads::assessment_own_allowances()
    ),
    built_view!(
        "assessment_paper_versions",
        crate::exam_papers::versions(crate::exam_papers::Scope::Assessment)
    ),
    // Only the learner's own current submission may be locked. Paper
    // versions are separate and never authorize a submission file.
    built_view!("assessment_upload", reads::assessment_upload()),
    built_view!("assessment_text_roster", reads::assessment_text_roster()),
    built_view!("assessment_time_history", reads::assessment_time_history()),
    built_view!("assessment_text_exams", reads::assessment_text_exams()),
    built_view!(
        "assessment_text_attempts",
        reads::assessment_text_attempts()
    ),
    built_view!(
        "assessment_review_versions",
        reads::assessment_review_versions()
    ),
    built_view!(
        "assessment_review_current",
        reads::assessment_review_current()
    ),
];
