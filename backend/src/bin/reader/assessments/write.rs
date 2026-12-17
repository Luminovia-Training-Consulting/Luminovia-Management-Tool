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
