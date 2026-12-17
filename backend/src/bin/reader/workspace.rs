use super::Projection;
#[path = "workspace/activity.rs"]
mod activity;
#[path = "workspace/detail.rs"]
mod detail;
#[path = "workspace/files.rs"]
mod files;
#[path = "workspace/scope.rs"]
mod scope;
#[path = "workspace/write.rs"]
mod write;

pub(super) use write::commands;

pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("reader_ws_scope", scope::reader_ws_scope()),
    built_view!("ws_course_base", scope::ws_course_base()),
    built_view!("ws_course_times", scope::ws_course_times()),
    built_view!("ws_catalogue_index", scope::ws_catalogue_index()),
    built_view!("ws_catalogue_teachers", scope::ws_catalogue_teachers()),
    built_view!("ws_catalogue_sessions", scope::ws_catalogue_sessions()),
    built_view!("reader_ws_detail", scope::reader_ws_detail()),
    built_view!("ws_detail_facts", scope::ws_detail_facts()),
    built_view!("ws_contact_facts", scope::ws_contact_facts()),
    built_view!("ws_session_facts", scope::ws_session_facts()),
    built_view!("ws_roster", activity::ws_roster()),
    built_view!("ws_register", activity::ws_register()),
    built_view!("ws_audit", activity::ws_audit()),
    built_view!("ws_preparation", activity::ws_preparation()),
    built_view!("ws_questions", activity::ws_questions()),
    built_view!("ws_notebook", activity::ws_notebook()),
    built_view!("ws_feedback", activity::ws_feedback()),
    built_view!("ws_feedback_facts", activity::ws_feedback_facts()),
    built_view!("ws_completion", activity::ws_completion()),
    built_view!("ws_repeat_candidates", activity::ws_repeat_candidates()),
    built_view!("reader_ws_files", files::reader_ws_files()),
    built_view!("ws_files", files::ws_files()),
    built_view!("ws_share", files::ws_share()),
    built_view!("ws_exam_revisions", detail::ws_exam_revisions()),
    built_view!("ws_exam_window", detail::ws_exam_window()),
    built_view!("ws_exam_files", ws_exam_files()),
    built_view!("reader_ws_quiz", detail::reader_ws_quiz()),
    built_view!("ws_pending_draws", detail::ws_pending_draws()),
    built_view!("ws_quiz_settings", detail::ws_quiz_settings()),
    built_view!("ws_quiz_attempt_facts", detail::ws_quiz_attempt_facts()),
    built_view!("ws_draft", detail::ws_draft()),
    built_view!("ws_prompt_facts_v2", detail::ws_prompt_facts_v2()),
    built_view!("ws_writer", detail::ws_writer()),
    built_view!("ws_share_source", files::ws_share_source()),
    built_view!("ws_scoring", detail::ws_scoring()),
    built_view!("ws_grade_attempts", detail::ws_grade_attempts()),
];

fn ws_exam_files() -> sea_query::SelectStatement {
    use crate::commands::{setting, uid};
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

    let now = || Expr::from(Func::cust("pg_catalog.statement_timestamp"));
    let end = Expr::from(
        Func::cust("NULLIF")
            .arg(setting("luminovia.exam_window_end"))
            .arg(""),
    )
    .cast_as("timestamptz");
    let permitted = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "ws_exam_window"), "win")
            .and_where(Expr::col(("win", "id")).equals(("c", "id")))
            .and_where(Expr::col(("win", "actor")).eq(uid()))
            .and_where(Expr::col(("win", "version")).equals(("t", "version")))
            .and_where(
                Expr::col("win")
                    .cast_as("text")
                    .eq(setting("luminovia.exam_window_key")),
            )
            .and_where(now().lt(end.clone()))
            .take(),
    );
    let time = Expr::col(("t", "run_id"))
        .is_null()
        .or(Expr::col(("t", "published_at"))
            .is_null()
            .and(now().gte(Expr::col(("t", "starts_at"))))
            .and(now().lt(Expr::col(("t", "ends_at"))).or(permitted)));
    let newer = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "newer")
            .join_as(
                JoinType::InnerJoin,
                ("private", "course_exam_documents"),
                "x",
                Expr::col(("x", "version_id")).equals(("newer", "id")),
            )
            .and_where(Expr::col(("newer", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("newer", "version")).gt(Expr::col(("v", "version"))))
            .and_where(Expr::col(("x", "run_id")).equals(("c", "id")))
            .and_where(Expr::col(("x", "audience")).eq("students"))
            .take(),
    );

    let staff = Expr::col(("c", "staff"));
    let actor = staff.clone().or(Expr::col(("c", "client")));
    let remove = actor
        .clone()
        .and(Expr::col(("c", "writable")))
        .and(Expr::col(("e", "created_by")).eq(uid()))
        .and(Expr::col(("d", "owner_id")).eq(uid()));
    Query::select()
        .column(("e", "id"))
        .expr_as(Expr::col(("v", "original_name")), "name")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns([("v", "version"), ("e", "audience"), ("e", "created_at")])
        .expr_as(Func::coalesce([remove, Expr::val(false)]), "can_remove")
        .from_as(("private", "reader_ws_detail"), "c")
        .join_as(
            JoinType::InnerJoin,
            ("private", "course_exam_documents"),
            "e",
            Expr::col(("e", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("e", "removed_at")).is_null()),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("e", "version_id"))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "sha256")).is_not_null())
                .and(Expr::col(("v", "mime_type")).eq("application/pdf")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_exam_settings"),
            "settings",
            Expr::col(("settings", "run_id")).equals(("c", "id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_timed_exams"),
            "t",
            Expr::col(("t", "run_id")).equals(("c", "id")),
        )
        .and_where(Expr::col(("c", "premium")))
        .and_where(Expr::col(("e", "audience")).eq("students").or(staff))
        .and_where(
            actor.or(Expr::col(("settings", "required"))
                .and(time)
                .and(newer.not())),
        )
        .and_where(Expr::col(("c", "internal")).or(workspace_exam_external()))
        .take()
}
fn workspace_exam_external() -> sea_query::Expr {
    use sea_query::{Expr, ExprTrait, Func, JoinType, Query, extension::postgres::PgBinOper};
    let document_link = |table, filter| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .join_as(
                    JoinType::InnerJoin,
                    ("public", "document_versions"),
                    "u",
                    Expr::col(("u", "id")).equals(("x", "version_id")),
                )
                .and_where(Expr::col(("u", "document_id")).equals(("d", "id")))
                .and_where(filter)
                .take(),
        )
    };
    let direct = |table| {
        Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from_as(("private", table), "x")
                .and_where(Expr::col(("x", "document_id")).equals(("d", "id")))
                .take(),
        )
    };
    let version_staff = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "course_exam_documents"), "x")
            .and_where(Expr::col(("x", "version_id")).equals(("v", "id")))
            .and_where(Expr::col(("x", "audience")).eq("exam_staff"))
            .take(),
    );
    let wrong = |field| {
        Expr::col(("x", field))
            .ne("exam_staff")
            .or(Expr::col(("x", "run_id")).ne(Expr::col(("c", "id"))))
    };
    let student = Expr::col(("e", "audience"))
        .eq("students")
        .and(Expr::col(("settings", "required")))
        .and(version_staff.not());
    let staff = Expr::col(("e", "audience"))
        .eq("exam_staff")
        .and(Expr::col(("d", "kind")).eq("material"))
        .and(document_link("academy_course_material_intake", wrong("purpose")).not())
        .and(document_link("course_resources", Expr::col(("x", "removed_at")).is_null()).not())
        .and(document_link("course_exam_documents", wrong("audience")).not());
    Expr::col(("v", "sha256"))
        .binary(PgBinOper::Regex, "^[0-9a-f]{64}$")
        .and(
            Expr::from(
                Func::cust("NULLIF")
                    .arg(Func::cust("pg_catalog.btrim").arg(Expr::col(("v", "scanner_version"))))
                    .arg(""),
            )
            .is_not_null(),
        )
        .and(crate::file_receipts::unfenced())
        .and(direct("support_attachments").not())
        .and(direct("accounting_customer_invoices").not())
        .and(direct("accounting_customer_credit_notes").not())
        .and(student.or(staff))
}
