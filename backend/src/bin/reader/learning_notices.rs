//! Notification grants use the exact saved LMS row and its current authorized
//! course scope. Recipient groups carry only identifiers.
use super::{Projection, commands::Commands};
#[path = "learning_notices/hooks.rs"]
mod hooks;
pub(super) use hooks::{install, trigger_pins};

use sea_query::{Expr, ExprTrait, Query, SelectStatement, UnionType};
mod extra {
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
}
mod recipients {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    pub(super) fn workspace() -> SelectStatement {
        workspace_from("learning_notice_workspace_facts")
    }

    pub(super) fn workspace_from(facts_view: &'static str) -> SelectStatement {
        let mut only_user = Query::select()
            .expr_as(Expr::col(("a", "only_user")), "user_id")
            .and_where(Expr::col(("a", "only_user")).is_not_null())
            .take();
        let learners = Query::select()
            .column(("e", "user_id"))
            .from_as(("public", "course_enrolments"), "e")
            .and_where(Expr::col(("a", "learners")))
            .and_where(Expr::col(("e", "course_run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
            .take();
        let staff = Query::select()
            .column(("c", "lecturer_id"))
            .from_as(("public", "job_claims"), "c")
            .join_as(
                JoinType::InnerJoin,
                ("public", "jobs"),
                "j",
                Expr::col(("j", "id")).equals(("c", "job_id")),
            )
            .and_where(Expr::col(("a", "staff")))
            .and_where(Expr::col(("j", "course_run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("c", "status")).eq("confirmed"))
            .and_where(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "user_roles"), "u")
                    .and_where(Expr::col(("u", "user_id")).equals(("c", "lecturer_id")))
                    .and_where(Expr::col(("u", "role")).is_in(["lecturer", "senior_lecturer"]))
                    .take(),
            ))
            .take();
        let duplicate_org = Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "client_organisation_memberships"), "other")
            .join_as(
                JoinType::InnerJoin,
                ("public", "organisations"),
                "org",
                Expr::col(("org", "id"))
                    .equals(("other", "organisation_id"))
                    .and(Expr::col(("org", "archived_at")).is_null()),
            )
            .and_where(Expr::col(("other", "user_id")).equals(("m", "user_id")))
            .and_where(Expr::col(("other", "removed_at")).is_null())
            .offset(1)
            .limit(1)
            .take();
        let clients = Query::select()
            .column(("m", "user_id"))
            .from_as(("public", "client_organisation_memberships"), "m")
            .join_as(
                JoinType::InnerJoin,
                ("public", "user_roles"),
                "u",
                Expr::col(("u", "user_id"))
                    .equals(("m", "user_id"))
                    .and(Expr::col(("u", "role")).eq("client")),
            )
            .and_where(Expr::col(("a", "clients")))
            .and_where(Expr::col(("m", "organisation_id")).equals(("a", "organisation_id")))
            .and_where(Expr::col(("m", "removed_at")).is_null())
            .and_where(
                Expr::col(("a", "internal"))
                    .eq(false)
                    .or(Expr::exists(duplicate_org).not()),
            )
            .take();
        let recipients = only_user
            .union(UnionType::Distinct, learners)
            .union(UnionType::Distinct, staff)
            .union(UnionType::Distinct, clients)
            .take();
        Query::select()
            .expr_as(Expr::col(("p", "id")), "user_id")
            .expr(Expr::col(("a", "kind")))
            .expr(Expr::col(("a", "resource_id")))
            .from_as(("private", facts_view), "a")
            .join_lateral(JoinType::InnerJoin, recipients, "x", Expr::val(true))
            .join_as(
                JoinType::InnerJoin,
                ("public", "profiles"),
                "p",
                Expr::col(("p", "id"))
                    .equals(("x", "user_id"))
                    .and(Expr::col(("p", "active"))),
            )
            .and_where(
                Expr::col(("p", "id"))
                    .ne(Expr::col(("a", "actor")))
                    .or(Expr::col(("a", "kind"))
                        .eq("course_completion_issued")
                        .and(Expr::col(("a", "internal")).eq(false))),
            )
            .take()
    }
}
mod request {
    use crate::commands::{path, setting, setting_uuid};
    use sea_query::JoinType::CrossJoin;
    use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

    pub(super) fn learning_notice_request() -> SelectStatement {
        let now = || Func::cust("statement_timestamp");
        let licensed = Expr::col(("i", "licensed_release"))
            .equals(("i", "installed_release"))
            .and(Expr::col(("i", "starts_at")).lte(now()))
            .and(Expr::col(("i", "expires_at")).gt(now()));
        let revision: Expr = Func::cust("nullif")
            .arg(setting("luminovia.learning_notice_revision"))
            .arg("")
            .into();
        Query::select()
            .expr_as(Expr::col(("a", "id")), "actor")
            .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
            .expr_as(Func::coalesce([licensed, Expr::val(false)]), "licensed")
            .expr_as(path(), "route")
            .expr_as(setting("luminovia.learning_notice_kind"), "kind")
            .expr_as(setting_uuid("luminovia.learning_notice_run"), "run_id")
            .expr_as(setting_uuid("luminovia.learning_notice_row"), "row_id")
            .expr_as(
                setting_uuid("luminovia.learning_notice_resource"),
                "resource_id",
            )
            .expr_as(setting_uuid("luminovia.learning_notice_person"), "person")
            .expr_as(revision.cast_as("integer"), "revision")
            .expr_as(setting("luminovia.learning_notice_qualifier"), "qualifier")
            .from_as(("private", "reader_identity"), "a")
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
            .take()
    }
}
mod scope {
    use crate::commands::selected_uuid;
    use sea_query::JoinType::{CrossJoin, InnerJoin};
    use sea_query::{Asterisk, Expr, ExprTrait, Query, SelectStatement};

    fn c(alias: &'static str, field: &'static str) -> Expr {
        Expr::col((alias, field))
    }
    fn source(table: &'static str, alias: &'static str) -> SelectStatement {
        Query::select()
            .expr(1)
            .from_as(("private", table), alias)
            .take()
    }
    fn kind(name: &'static str) -> Expr {
        c("a", "kind").eq(name)
    }
    fn route(name: &'static str) -> Expr {
        c("a", "route").eq(name)
    }

    fn workspace_writer() -> Expr {
        let operation = |notice, action| kind(notice).and(c("w", "operation").eq(action));
        let staff = || c("w", "staff");
        let premium = || c("w", "premium");
        let learner = || c("w", "learner");
        let gates = operation("course_preparation_updated", "preparation_toggle")
            .and(staff())
            .or(operation("course_question", "question")
                .and(premium())
                .and(staff().or(learner())))
            .or(operation("course_answer", "answer")
                .and(premium())
                .and(staff()))
            .or(operation("course_resource_shared", "resource_share")
                .and(staff().or(c("w", "client"))))
            .or(operation("course_quiz_published", "quiz_config")
                .and(premium())
                .and(staff()))
            .or(operation("course_attendance_updated", "attendance_verify")
                .and(premium())
                .and(staff())
                .and(c("w", "session_key").equals(("a", "row_id")))
                .and(c("w", "subject").equals(("a", "person"))))
            .or(operation("course_completion_issued", "completion_issue")
                .and(premium())
                .and(learner()))
            .or(operation("course_completion_revoked", "completion_revoke")
                .and(premium())
                .and(staff()));
        Expr::exists(
            source("ws_writer", "w")
                .and_where(c("w", "id").equals(("a", "run_id")))
                .and_where(c("w", "actor").equals(("a", "actor")))
                .and_where(gates)
                .take(),
        )
    }
    fn worksheet() -> Expr {
        let premium = source("company_premium_settings", "p")
            .join_as(
                InnerJoin,
                ("public", "organisations"),
                "o",
                c("o", "id")
                    .equals(("p", "organisation_id"))
                    .and(c("o", "archived_at").is_null()),
            )
            .and_where(c("p", "organisation_id").equals(("r", "organisation_id")))
            .and_where(c("p", "enabled"))
            .and_where(c("p", "activation"))
            .take();
        let external = c("a", "licensed").and(c("a", "kind").is_in([
            "course_resource_shared",
            "course_attendance_updated",
            "course_completion_issued",
            "course_completion_revoked",
        ]));
        Expr::case(
            c("a", "internal"),
            c("i", "enabled").and(Expr::exists(premium)),
        )
        .finally(external)
        .into()
    }
    fn scoped(gate: Expr) -> SelectStatement {
        Query::select()
            .column(("a", Asterisk))
            .column(("r", "organisation_id"))
            .expr_as(worksheet(), "workspace_enabled")
            .from_as(("private", "learning_notice_request"), "a")
            .join_as(
                InnerJoin,
                ("public", "course_runs"),
                "r",
                c("r", "id").equals(("a", "run_id")),
            )
            .join_as(
                CrossJoin,
                ("private", "reader_installation"),
                "i",
                Expr::val(true),
            )
            .and_where(c("a", "resource_id").is_not_null())
            .and_where(gate)
            .take()
    }

    pub(super) fn scope_workspace() -> SelectStatement {
        scoped(
            c("a", "route")
                .is_in([
                    "/rpc/course_workspace_action",
                    "/rpc/academy_learning_action",
                ])
                .and(workspace_writer()),
        )
    }

    pub(super) fn scope_session_attendance() -> SelectStatement {
        let attendance = source("att_session", "s")
            .and_where(c("s", "run_id").equals(("a", "run_id")))
            .and_where(c("s", "id").equals(("a", "row_id")))
            .and_where(c("s", "user_key").equals(("a", "person")))
            .take();
        scoped(
            c("a", "route")
                .is_in([
                    "/rpc/save_course_session_attendance",
                    "/rpc/import_course_session_attendance",
                ])
                .and(kind("course_attendance_updated"))
                .and(Expr::exists(attendance)),
        )
    }

    fn assessment_exists() -> Expr {
        Expr::exists(
            source("assessment_course", "s")
                .and_where(c("s", "id").equals(("a", "run_id")))
                .and_where(c("s", "staff"))
                .and_where(c("s", "writable"))
                .take(),
        )
    }

    pub(super) fn scope_bank_quiz() -> SelectStatement {
        scoped(
            route("/rpc/course_question_bank_action")
                .and(kind("course_quiz_published"))
                .and(assessment_exists()),
        )
    }

    pub(super) fn scope_exam() -> SelectStatement {
        scoped(
            route("/rpc/course_text_exam_action")
                .and(kind("course_text_exam_graded"))
                .and(assessment_exists()),
        )
    }

    pub(super) fn scope_weighted() -> SelectStatement {
        let grading = source("grading_subject", "s")
            .and_where(c("s", "run").equals(("a", "run_id")))
            .and_where(c("s", "user_id").equals(("a", "person")))
            .and_where(c("s", "assessor"))
            .and_where(c("s", "writable"))
            .take();
        scoped(
            route("/rpc/course_weighted_gradebook_command")
                .and(kind("course_weighted_grade_released"))
                .and(Expr::exists(grading)),
        )
    }

    pub(super) fn scope_enrolled() -> SelectStatement {
        let target = source("enrol_target", "s")
            .and_where(c("s", "id").equals(("a", "run_id")))
            .and_where(c("s", "person").equals(("a", "person")))
            .take();
        scoped(
            kind("academy_course_enrolled")
                .and(c("a", "internal").not())
                .and(c("a", "licensed"))
                .and(route("/rpc/manage_course_enrolment"))
                .and(Expr::exists(target)),
        )
    }

    pub(super) fn scope_participant_enrolled() -> SelectStatement {
        let assignment = source("participant_target", "s")
            .and_where(c("s", "org").equals(("r", "organisation_id")))
            .and_where(c("s", "target").equals(("a", "person")))
            .and_where(selected_uuid(c("r", "id"), "luminovia.participant_runs"))
            .take();
        scoped(
            kind("academy_course_enrolled")
                .and(c("a", "internal").not())
                .and(c("a", "licensed"))
                .and(route("/rpc/assign_company_participant_courses"))
                .and(c("r", "archived_at").is_null())
                .and(Expr::exists(assignment)),
        )
    }

    pub(super) fn scope_assigned() -> SelectStatement {
        let coursework = source("coursework_scope", "s")
            .and_where(c("s", "id").equals(("a", "run_id")))
            .and_where(c("s", "task").equals(("a", "resource_id")))
            .and_where(c("s", "writable"))
            .and_where(c("s", "staff").or(c("s", "editor")))
            .take();
        scoped(
            route("/rpc/course_assignment_action")
                .and(kind("course_assignment_published"))
                .and(c("a", "internal").or(c("a", "licensed")))
                .and(Expr::exists(coursework)),
        )
    }

    pub(super) fn learning_notice_scope() -> SelectStatement {
        let select_all = |view: &'static str| {
            Query::select()
                .column(Asterisk)
                .from(("private", view))
                .take()
        };
        let mut query = select_all("learning_notice_scope_workspace");
        for view in [
            "learning_notice_scope_session_attendance",
            "learning_notice_scope_bank_quiz",
            "learning_notice_scope_weighted",
            "learning_notice_scope_exam",
            "learning_notice_scope_enrolled",
            "learning_notice_scope_participant_enrolled",
            "learning_notice_scope_assigned",
        ] {
            query.union(sea_query::UnionType::All, select_all(view));
        }
        query
    }
}
mod workspace {
    use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement, UnionType};

    fn quiz_fact() -> SelectStatement {
        Query::select()
            .expr_as(Expr::val(None::<String>).cast_as("uuid"), "only_user")
            .expr_as(Expr::val(false), "staff")
            .expr_as(Expr::val(false), "clients")
            .expr_as(Expr::val(true), "learners")
            .from_as(("private", "course_quizzes"), "q")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_quiz_versions"),
                "v",
                Expr::col(("v", "run_id"))
                    .equals(("q", "run_id"))
                    .and(Expr::col(("v", "version")).equals(("q", "version")))
                    .and(Expr::col(("v", "published")).eq(true)),
            )
            .and_where(Expr::col(("a", "kind")).eq("course_quiz_published"))
            .and_where(Expr::col(("q", "run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("a", "resource_id")).equals(("q", "run_id")))
            .and_where(Expr::col(("v", "version")).equals(("a", "revision")))
            .take()
    }

    fn attendance_fact() -> SelectStatement {
        Query::select()
            .expr_as(Expr::col(("m", "user_id")), "only_user")
            .expr_as(Expr::val(false), "staff")
            .expr_as(Expr::val(false), "clients")
            .expr_as(Expr::val(false), "learners")
            .from_as(("public", "course_sessions"), "s")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_attendance"),
                "m",
                Expr::col(("m", "session_id"))
                    .equals(("s", "id"))
                    .and(Expr::col(("m", "user_id")).equals(("a", "person"))),
            )
            .and_where(Expr::col(("a", "kind")).eq("course_attendance_updated"))
            .and_where(Expr::col(("s", "course_run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("s", "id")).equals(("a", "resource_id")))
            .and_where(Expr::col(("s", "id")).equals(("a", "row_id")))
            .take()
    }

    fn all_workspace_laterals() -> SelectStatement {
        let mut prep = Query::select()
            .expr_as(Expr::val(None::<String>).cast_as("uuid"), "only_user")
            .expr_as(Expr::val(true), "staff")
            .expr_as(Expr::col(("p", "client_visible")), "clients")
            .expr_as(Expr::val(false), "learners")
            .from_as(("private", "course_preparation_items"), "p")
            .and_where(Expr::col(("a", "kind")).eq("course_preparation_updated"))
            .and_where(Expr::col(("p", "run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("p", "id")).equals(("a", "resource_id")))
            .and_where(Expr::col(("p", "id")).equals(("a", "row_id")))
            .and_where(Expr::col(("p", "updated_by")).equals(("a", "actor")))
            .take();
        let question = Query::select()
            .expr(Expr::case(
                Expr::col(("a", "kind")).eq("course_answer"),
                Expr::col(("q", "author_id")),
            ))
            .expr(Expr::col(("a", "kind")).eq("course_question"))
            .expr(Expr::val(false))
            .expr(Expr::val(false))
            .from_as(("private", "course_questions"), "q")
            .and_where(Expr::col(("a", "kind")).is_in(["course_question", "course_answer"]))
            .and_where(Expr::col(("q", "run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("q", "id")).equals(("a", "resource_id")))
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("course_question")
                    .and(Expr::col(("q", "author_id")).equals(("a", "actor")))
                    .or(Expr::col(("a", "kind"))
                        .eq("course_answer")
                        .and(Expr::col(("q", "id")).equals(("a", "row_id")))
                        .and(Expr::col(("q", "answered_by")).equals(("a", "actor")))),
            )
            .take();
        let resource = Query::select()
            .expr(Expr::val(None::<String>))
            .expr(Expr::val(true))
            .expr(Expr::col(("r", "audience")).is_in(["client", "all"]))
            .expr(Expr::col(("r", "audience")).is_in(["participants", "all"]))
            .from_as(("private", "course_resources"), "r")
            .and_where(Expr::col(("a", "kind")).eq("course_resource_shared"))
            .and_where(Expr::col(("r", "run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("r", "id")).equals(("a", "resource_id")))
            .and_where(Expr::col(("r", "version_id")).equals(("a", "row_id")))
            .and_where(Expr::col(("r", "audience")).equals(("a", "qualifier")))
            .and_where(Expr::col(("r", "removed_at")).is_null())
            .take();
        let quiz = quiz_fact();
        let attendance = attendance_fact();
        let completion = Query::select()
            .expr(Expr::col(("r", "user_id")))
            .expr(Expr::val(false))
            .expr(Expr::val(false))
            .expr(Expr::val(false))
            .from_as(("private", "course_completion_records"), "r")
            .and_where(Expr::col(("r", "run_id")).equals(("a", "run_id")))
            .and_where(Expr::col(("r", "id")).equals(("a", "resource_id")))
            .and_where(
                Expr::col(("a", "kind"))
                    .eq("course_completion_issued")
                    .and(Expr::col(("r", "revoked_at")).is_null())
                    .and(Expr::col(("r", "user_id")).equals(("a", "actor")))
                    .or(Expr::col(("a", "kind"))
                        .eq("course_completion_revoked")
                        .and(Expr::col(("r", "revoked_at")).is_not_null())
                        .and(Expr::col(("r", "id")).equals(("a", "row_id")))
                        .and(Expr::col(("r", "revoked_by")).equals(("a", "actor")))),
            )
            .take();
        prep.union(UnionType::All, question)
            .union(UnionType::All, resource)
            .union(UnionType::All, quiz)
            .union(UnionType::All, attendance)
            .union(UnionType::All, completion)
            .take()
    }

    fn facts_from(scope_view: &'static str, lateral: SelectStatement) -> SelectStatement {
        Query::select()
            .column(("a", sea_query::Asterisk))
            .columns([
                ("x", "only_user"),
                ("x", "staff"),
                ("x", "clients"),
                ("x", "learners"),
            ])
            .from_as(("private", scope_view), "a")
            .join_lateral(JoinType::InnerJoin, lateral, "x", Expr::val(true))
            .and_where(Expr::col(("a", "workspace_enabled")).eq(true))
            .take()
    }

    pub(super) fn facts_workspace() -> SelectStatement {
        facts_from("learning_notice_scope_workspace", all_workspace_laterals())
    }

    pub(super) fn facts_session_attendance() -> SelectStatement {
        facts_from(
            "learning_notice_scope_session_attendance",
            attendance_fact(),
        )
    }

    pub(super) fn facts_bank_quiz() -> SelectStatement {
        facts_from("learning_notice_scope_bank_quiz", quiz_fact())
    }

    pub(super) fn learning_notice_workspace_facts() -> SelectStatement {
        facts_from("learning_notice_scope", all_workspace_laterals())
    }
}
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!(
        "learning_notice_request",
        request::learning_notice_request()
    ),
    built_view!("learning_notice_scope_workspace", scope::scope_workspace()),
    built_view!(
        "learning_notice_scope_session_attendance",
        scope::scope_session_attendance()
    ),
    built_view!("learning_notice_scope_bank_quiz", scope::scope_bank_quiz()),
    built_view!("learning_notice_scope_weighted", scope::scope_weighted()),
    built_view!("learning_notice_scope_exam", scope::scope_exam()),
    built_view!("learning_notice_scope_enrolled", scope::scope_enrolled()),
    built_view!(
        "learning_notice_scope_participant_enrolled",
        scope::scope_participant_enrolled()
    ),
    built_view!("learning_notice_scope_assigned", scope::scope_assigned()),
    built_view!("learning_notice_scope", scope::learning_notice_scope()),
    built_view!(
        "learning_notice_workspace_facts_workspace",
        workspace::facts_workspace()
    ),
    built_view!(
        "learning_notice_workspace_facts_session_attendance",
        workspace::facts_session_attendance()
    ),
    built_view!(
        "learning_notice_workspace_facts_bank_quiz",
        workspace::facts_bank_quiz()
    ),
    built_view!(
        "learning_notice_workspace_facts",
        workspace::learning_notice_workspace_facts()
    ),
    built_view!(
        "learning_notice_recipients_workspace",
        recipients::workspace_from("learning_notice_workspace_facts_workspace")
    ),
    built_view!(
        "learning_notice_recipients_session_attendance",
        recipients::workspace_from("learning_notice_workspace_facts_session_attendance")
    ),
    built_view!(
        "learning_notice_recipients_bank_quiz",
        recipients::workspace_from("learning_notice_workspace_facts_bank_quiz")
    ),
    built_view!(
        "learning_notice_recipients_weighted",
        extra::weighted_from("learning_notice_scope_weighted")
    ),
    built_view!(
        "learning_notice_recipients_exam",
        extra::exam_from("learning_notice_scope_exam")
    ),
    built_view!(
        "learning_notice_recipients_enrolled",
        extra::enrolled_from("learning_notice_scope_enrolled")
    ),
    built_view!(
        "learning_notice_recipients_participant_enrolled",
        extra::enrolled_from("learning_notice_scope_participant_enrolled")
    ),
    built_view!(
        "learning_notice_recipients_assigned",
        extra::assigned_from("learning_notice_scope_assigned")
    ),
    built_view!("learning_notice_recipients", learning_notice_recipients()),
];

fn learning_notice_recipients() -> SelectStatement {
    recipients::workspace()
        .union(UnionType::All, extra::weighted())
        .union(UnionType::All, extra::exam())
        .union(UnionType::All, extra::enrolled())
        .union(UnionType::All, extra::assigned())
        .take()
}

pub(super) fn commands(c: &mut Commands<'_, impl std::io::Write>) -> std::io::Result<()> {
    for (suffix, scope_view, recipients_view) in [
        (
            "write_workspace",
            "learning_notice_scope_workspace",
            "learning_notice_recipients_workspace",
        ),
        (
            "write_session_attendance",
            "learning_notice_scope_session_attendance",
            "learning_notice_recipients_session_attendance",
        ),
        (
            "write_bank_quiz",
            "learning_notice_scope_bank_quiz",
            "learning_notice_recipients_bank_quiz",
        ),
        (
            "write_weighted",
            "learning_notice_scope_weighted",
            "learning_notice_recipients_weighted",
        ),
        (
            "write_exam",
            "learning_notice_scope_exam",
            "learning_notice_recipients_exam",
        ),
        (
            "write_enrolled",
            "learning_notice_scope_enrolled",
            "learning_notice_recipients_enrolled",
        ),
        (
            "write_participant_enrolled",
            "learning_notice_scope_participant_enrolled",
            "learning_notice_recipients_participant_enrolled",
        ),
        (
            "write_assigned",
            "learning_notice_scope_assigned",
            "learning_notice_recipients_assigned",
        ),
        (
            "write",
            "learning_notice_scope",
            "learning_notice_recipients",
        ),
    ] {
        let scope = Query::select().expr(1).from(("private", scope_view)).take();
        let recipients = Query::select()
            .columns(["user_id", "kind", "resource_id"])
            .from(("private", recipients_view))
            .take();
        c.install_built(
            "learning_notice_",
            Expr::exists(scope),
            &[(
                suffix,
                "user_id,kind,resource_id,created_at,read_at",
                "public.notifications",
                Expr::tuple([
                    Expr::col("user_id"),
                    Expr::col("kind"),
                    Expr::col("resource_id"),
                ])
                .in_subquery(recipients),
                "select,insert(user_id,kind,resource_id),update(created_at,read_at)",
            )],
        )?;
    }
    Ok(())
}

#[test]
fn notice_recipients_deduplicate_workspace_groups_and_keep_exact_row_gates() {
    use sea_query::PostgresQueryBuilder;
    let recipients = learning_notice_recipients().to_string(PostgresQueryBuilder);
    assert_eq!(recipients.matches(" UNION ALL ").count(), 4);
    assert_eq!(recipients.matches(" UNION ").count(), 7);
    assert!(recipients.contains("LIMIT 1 OFFSET 1"));
    assert!(recipients.contains(r#""t"."released_by" = "a"."actor""#));
    assert!(recipients.contains(r#""pref"."job_updates""#));
    let workspace = workspace::learning_notice_workspace_facts().to_string(PostgresQueryBuilder);
    assert_eq!(workspace.matches(" UNION ALL ").count(), 5);
    assert!(workspace.contains(r#""r"."version_id" = "a"."row_id""#));
    assert!(workspace.contains(r#""r"."audience" = "a"."qualifier""#));
}

#[test]
fn learning_notice_scopes_isolate_each_writer_view() {
    use sea_query::PostgresQueryBuilder;
    let all_writers = [
        "ws_writer",
        "att_session",
        "assessment_course",
        "grading_subject",
        "enrol_target",
        "participant_target",
        "coursework_scope",
    ];
    for (name, stmt, expected_writer) in [
        ("workspace", scope::scope_workspace(), "ws_writer"),
        (
            "session_attendance",
            scope::scope_session_attendance(),
            "att_session",
        ),
        ("bank_quiz", scope::scope_bank_quiz(), "assessment_course"),
        ("weighted", scope::scope_weighted(), "grading_subject"),
        ("exam", scope::scope_exam(), "assessment_course"),
        ("enrolled", scope::scope_enrolled(), "enrol_target"),
        (
            "participant_enrolled",
            scope::scope_participant_enrolled(),
            "participant_target",
        ),
        ("assigned", scope::scope_assigned(), "coursework_scope"),
    ] {
        let sql = stmt.to_string(PostgresQueryBuilder);
        assert!(
            sql.contains(&format!(r#""private"."{expected_writer}""#)),
            "{name} missing {expected_writer}"
        );
        for other in all_writers
            .iter()
            .filter(|writer| **writer != expected_writer)
        {
            assert!(
                !sql.contains(&format!(r#""private"."{other}""#)),
                "{name} leaked unrelated writer {other}"
            );
        }
    }
}
