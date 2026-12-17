//! Every operation is tied to the course selected by the workspace writer.
use crate::commands::{Commands, filtered_member, member, scalar_field, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use std::io::{self, Write};
const WRITER: &str = "ws_writer";
const SOURCE: &str = "ws_share_source";
pub(crate) fn commands(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    locks(c)?;
    standard(c)?;
    premium(c)
}
fn col(k: &'static str) -> Expr {
    Expr::col(k)
}
fn w(k: &'static str) -> Expr {
    Expr::col(("w", k))
}
fn actor(k: &'static str) -> Expr {
    col(k).eq(uid())
}
fn org() -> Expr {
    scalar_field(WRITER, "organisation_id")
}
fn run() -> Expr {
    scalar_field(WRITER, "id")
}
fn writer(predicate: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", WRITER), "w")
            .and_where(predicate)
            .take(),
    )
}
fn permitted(predicate: Expr) -> Expr {
    filtered_member("run_id", WRITER, "id", predicate)
}
fn staff() -> Expr {
    permitted(col("staff"))
}
fn author(k: &'static str) -> Expr {
    permitted(col("staff").or(col("learner").and(actor(k))))
}
fn resource() -> Expr {
    let share = w("operation")
        .eq("resource_share")
        .and(member("version_id", SOURCE, "id"));
    let remove = w("operation")
        .eq("resource_remove")
        .and(Expr::col(("course_resources", "id")).eq(setting_uuid("luminovia.ws_resource")));
    writer(
        w("id")
            .equals(("course_resources", "run_id"))
            .and(w("staff").or(w("client")))
            .and(w("premium").or(Expr::col(("course_resources", "category")).eq("material")))
            .and(share.or(remove)),
    )
}
fn attendance() -> Expr {
    let user = || Expr::col(("course_attendance", "user_id"));
    let staff = w("staff").and(w("subject").eq(user()));
    let learner = w("learner").and(user().eq(uid()));
    Expr::exists(
        Query::select()
            .expr(1)
            .from_as(("private", WRITER), "w")
            .join_as(
                JoinType::InnerJoin,
                ("public", "course_sessions"),
                "s",
                Expr::col(("s", "course_run_id"))
                    .eq(w("id"))
                    .and(Expr::col(("s", "id")).eq(w("session_key"))),
            )
            .and_where(Expr::col(("s", "id")).equals(("course_attendance", "session_id")))
            .and_where(staff.or(learner))
            .take(),
    )
}
fn standard_access() -> Expr {
    writer(
        w("premium").or(w("internal").not().and(w("operation").is_in([
            "preparation_create",
            "preparation_toggle",
            "resource_acknowledge",
            "feedback",
            "notebook",
        ]))),
    )
}
fn locks(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "ws_lock_",
        writer(Expr::val(true)),
        &[
            (
                "run",
                "id",
                "public.course_runs",
                col("id").eq(run()).and(col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "platform",
                "singleton",
                "private.platform_lms_settings",
                col("singleton").and(col("enabled")),
                "select,update(singleton)",
            ),
            (
                "company",
                "id",
                "public.organisations",
                col("id").eq(org()).and(col("archived_at").is_null()),
                "select,update(id)",
            ),
            (
                "premium",
                "organisation_id",
                "private.company_premium_settings",
                col("organisation_id")
                    .eq(org())
                    .and(col("enabled"))
                    .and(col("activation")),
                "select,update(organisation_id)",
            ),
            (
                "account",
                "id",
                "public.profiles",
                actor("id").and(col("active")),
                "select,update(id)",
            ),
            (
                "roles",
                "role",
                "public.user_roles",
                actor("user_id"),
                "select,update(role)",
            ),
            (
                "claims",
                "id",
                "public.job_claims",
                actor("lecturer_id").and(col("status").eq("confirmed")).and(
                    col("job_id").in_subquery(
                        Query::select()
                            .column("id")
                            .from(("public", "jobs"))
                            .and_where(col("course_run_id").eq(run()))
                            .take(),
                    ),
                ),
                "select,update(id)",
            ),
            (
                "membership",
                "organisation_id",
                "public.client_organisation_memberships",
                actor("user_id")
                    .and(col("removed_at").is_null())
                    .and(col("organisation_id").eq(org())),
                "select,update(organisation_id)",
            ),
            (
                "enrolled",
                "user_id",
                "public.course_enrolments",
                col("status").is_in(["enrolled", "completed"]).and(writer(
                    w("staff")
                        .and(w("premium"))
                        .and(w("id").equals(("course_enrolments", "course_run_id")))
                        .and(w("subject").equals(("course_enrolments", "user_id"))),
                )),
                "select,update(user_id)",
            ),
            (
                "document",
                "id",
                "public.documents",
                member("id", SOURCE, "document_id"),
                "select,update(id)",
            ),
            (
                "version",
                "id",
                "public.document_versions",
                member("id", SOURCE, "id"),
                "select,update(id)",
            ),
            (
                "resource",
                concat!(
                    "id,run_id,version_id,audience,category,",
                    "ownership_kind,created_by,removed_at",
                ),
                "private.course_resources",
                resource(),
                "select,insert,update(category,removed_at)",
            ),
            (
                "audit",
                "actor_id,action,resource_id,details",
                "public.audit_events",
                actor("actor_id").and(col("action").is_in([
                    "course.resource_share",
                    "course.resource_remove",
                    "course.completion_revoked",
                    "course.gradebook_policy_published",
                    "course.gradebook_grade_published",
                    "course.gradebook_grade_corrected",
                ])),
                "insert",
            ),
        ],
    )
}
fn standard(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "ws_edit_",
        standard_access(),
        &[
            (
                "preparation",
                "id,run_id,label,client_visible,done,version,updated_at,updated_by",
                "private.course_preparation_items",
                staff(),
                "select,insert,update(done,version,updated_at,updated_by)",
            ),
            (
                "ack",
                "resource_id,user_id",
                "private.course_resource_acknowledgements",
                actor("user_id").and(filtered_member(
                    "resource_id",
                    "ws_files",
                    "id",
                    col("hidden").not(),
                )),
                "select,insert",
            ),
            (
                "notes",
                "run_id,user_id,body,version",
                "private.course_notebooks",
                actor("user_id").and(col("run_id").eq(run())),
                "select,insert,update(body,version)",
            ),
            (
                "feedback",
                "run_id,user_id,kind,rating,comment,version",
                "private.course_feedback",
                permitted(col("learner").or(col("client"))).and(actor("user_id")),
                "select,insert,update(rating,comment,version)",
            ),
        ],
    )
}
fn premium(c: &mut Commands<'_, impl Write>) -> io::Result<()> {
    c.install_built(
        "ws_edit_",
        writer(w("premium")),
        &[
            (
                "settings",
                "run_id,contact_id,version",
                "private.course_workspace_settings",
                permitted(col("manager")),
                "select,insert,update(version,contact_id)",
            ),
            (
                "questions",
                "id,run_id,body,author_id,answer,answered_by,version",
                "private.course_questions",
                author("author_id"),
                "select,insert,update(answer,answered_by,version)",
            ),
            (
                "attendance",
                "*",
                "private.course_attendance",
                attendance(),
                concat!(
                    "select,insert(session_id,user_id,state,minutes),",
                    "update(state,minutes,register_status,version,",
                    "updated_at)",
                ),
            ),
            (
                "history",
                "session_id,user_id,actor_id,old_state,new_state,reason",
                "private.course_attendance_audit",
                actor("actor_id").and(writer(
                    w("staff")
                        .and(w("session_key").equals(("course_attendance_audit", "session_id")))
                        .and(w("subject").equals(("course_attendance_audit", "user_id"))),
                )),
                "insert",
            ),
            (
                "cert",
                concat!(
                    "id,run_id,user_id,revoked_at,revoked_by,",
                    "revocation_reason,snapshot,academy_pdf_brand",
                ),
                "private.course_completion_records",
                author("user_id"),
                concat!(
                    "select,insert(run_id,user_id,snapshot,",
                    "academy_pdf_brand),update(revoked_at,revoked_by,",
                    "revocation_reason)",
                ),
            ),
            (
                "quiz",
                "run_id,version",
                "private.course_quizzes",
                staff(),
                "select,insert,update(version)",
            ),
            (
                "versions",
                "run_id,version,questions,pass_percent,max_attempts,published",
                "private.course_quiz_versions",
                staff(),
                "insert",
            ),
            (
                "attempt",
                "id,run_id,quiz_version,user_id,request_id,answers,score,passed",
                "private.course_quiz_attempts",
                actor("user_id").and(permitted(col("learner"))),
                "select,insert",
            ),
            (
                "policies",
                "run_id,version,scheme,bands,created_by",
                "private.course_gradebook_policies",
                staff(),
                "select,insert",
            ),
            (
                "grades",
                concat!(
                    "run_id,user_id,revision,attempt_id,quiz_version,",
                    "source_score,source_passed,policy_version,",
                    "grade_percent,grade_label,correction_reason,",
                    "created_by",
                ),
                "private.course_gradebook_revisions",
                writer(
                    w("staff")
                        .and(w("subject").equals(("course_gradebook_revisions", "user_id")))
                        .and(w("id").equals(("course_gradebook_revisions", "run_id"))),
                ),
                "select,insert",
            ),
        ],
    )
}
