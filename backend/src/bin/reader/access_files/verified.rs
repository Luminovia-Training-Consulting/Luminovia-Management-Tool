//! Only return the selected version after both the caller and file are verified.
use crate::file_receipts::{accepted, chat_attachment, unfenced};
use sea_query::{Expr, ExprTrait, JoinType::InnerJoin, Query, SelectStatement};

fn request(route: &'static str) -> SelectStatement {
    Query::select()
        .from_as(("private", "access_file_keys"), "a")
        .and_where(Expr::col(("a", "route")).eq(route))
        .take()
}

fn current_document() -> Expr {
    Expr::col(("d", "id"))
        .equals(("v", "document_id"))
        .and(Expr::col(("d", "current_version_id")).equals(("v", "id")))
}

pub(super) fn portfolio() -> SelectStatement {
    let own = Expr::col(("a", "kind"))
        .eq("own")
        .and(Expr::col(("e", "id")).equals(("a", "target")))
        .and(Expr::col(("e", "owner_id")).equals(("a", "id")));
    let share = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "learning_portfolio_shares"), "s")
        .join_as(
            InnerJoin,
            ("private", "paths_instructor"),
            "t",
            Expr::col(("t", "run")).equals(("s", "course_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "paths_learners"),
            "l",
            Expr::col(("l", "run"))
                .equals(("s", "course_id"))
                .and(Expr::col(("l", "learner")).equals(("e", "owner_id"))),
        )
        .and_where(Expr::col(("s", "id")).equals(("a", "target")))
        .and_where(Expr::col(("s", "entry_id")).equals(("e", "id")))
        .and_where(Expr::col(("s", "revision")).equals(("a", "revision")))
        .and_where(Expr::col(("s", "teacher_id")).equals(("a", "id")))
        .and_where(Expr::col(("s", "revoked_at")).is_null())
        .take();
    request("/rpc/learning_portfolio_evidence_access")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns(["original_name", "mime_type", "size_bytes", "sha256"].map(|c| ("v", c)))
        .join_as(
            InnerJoin,
            ("private", "learning_portfolio_evidence"),
            "link",
            Expr::col(("link", "version_id"))
                .equals(("a", "version_key"))
                .and(Expr::col(("link", "revision")).equals(("a", "revision"))),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_portfolio_entries"),
            "e",
            Expr::col(("e", "id"))
                .equals(("link", "entry_id"))
                .and(Expr::col(("e", "deleted_at")).is_null())
                .and(Expr::col(("e", "archived_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_portfolio_uploads"),
            "u",
            Expr::col(("u", "version_id")).equals(("link", "version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("u", "version_id"))
                .and(Expr::col(("v", "uploaded_by")).equals(("e", "owner_id")))
                .and(Expr::col(("v", "sha256")).equals(("u", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            current_document()
                .and(Expr::col(("d", "owner_id")).equals(("e", "owner_id")))
                .and(Expr::col(("d", "kind")).eq("portfolio_evidence"))
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(unfenced())
        .and_where(accepted(Expr::col(("a", "edition"))))
        .and_where(
            own.or(Expr::col(("a", "kind"))
                .eq("shared")
                .and(Expr::exists(share))),
        )
        .take()
}

fn chat_access() -> Expr {
    let internal = Expr::col(("a", "internal"));
    let admin = internal
        .clone()
        .and(Expr::col(("a", "admin")))
        .and(Expr::col(("a", "org")).equals(("r", "organisation_id")));
    let hidden = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "chat_hidden_messages"), "h")
        .and_where(Expr::col(("h", "message_id")).equals(("m", "id")))
        .and_where(Expr::col(("h", "user_id")).equals(("a", "id")))
        .take();
    let member = Query::select()
        .expr(Expr::val(1))
        .from_as(("public", "chat_members"), "cm")
        .and_where(Expr::col(("cm", "room_id")).equals(("room", "id")))
        .and_where(Expr::col(("cm", "user_id")).equals(("a", "id")))
        .and_where(Expr::col(("cm", "removed_at")).is_null())
        .take();
    let confirmed = Query::select()
        .expr(Expr::val(1))
        .from_as(("auth", "users"), "u")
        .and_where(Expr::col(("u", "id")).equals(("a", "id")))
        .and_where(Expr::col(("u", "email_confirmed_at")).is_not_null())
        .take();
    let learner = Expr::col(("c", "learner")).and(
        internal
            .clone()
            .and(Expr::col(("a", "participant")))
            .or(internal.clone().not().and(Expr::exists(confirmed))),
    );
    let eligible = Expr::col(("c", "manager"))
        .or(Expr::col(("c", "teacher")))
        .or(learner);
    let context = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "learning_file_context"), "c")
        .and_where(Expr::col(("c", "id")).equals(("r", "id")))
        .and_where(Expr::col(("c", "premium")))
        .and_where(
            internal
                .and(Expr::col(("c", "client")))
                .or(Expr::exists(member).and(eligible)),
        )
        .take();
    admin.or(Expr::col(("a", "org"))
        .is_null()
        .and(Expr::exists(hidden).not())
        .and(Expr::exists(context)))
}

pub(super) fn chat() -> SelectStatement {
    request("/rpc/course_chat_attachment_access")
        .expr_as(Expr::col(("v", "id")), "version_id")
        .columns(
            [
                "original_name",
                "mime_type",
                "size_bytes",
                "sha256",
                "object_path",
            ]
            .map(|c| ("v", c)),
        )
        .expr_as(Expr::col(("r", "id")), "run_id")
        .column(("r", "organisation_id"))
        .join_as(
            InnerJoin,
            ("public", "messages"),
            "m",
            Expr::col(("m", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("m", "deleted_at")).is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "chat_rooms"),
            "room",
            Expr::col(("room", "id"))
                .equals(("m", "room_id"))
                .and(Expr::col(("room", "kind")).eq("participant_course")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_runs"),
            "r",
            Expr::col(("r", "id")).equals(("room", "course_run_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("m", "document_id"))
                .and(Expr::col(("d", "room_id")).equals(("m", "room_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("a", "version_key"))
                .and(current_document()),
        )
        .and_where(chat_access())
        .and_where(chat_attachment(
            Expr::col(("a", "internal")),
            Expr::col(("r", "id")),
            accepted(Expr::col(("a", "edition"))),
        ))
        .take()
}

pub(super) fn scan() -> SelectStatement {
    request("/rpc/course_document_access")
        .column(("v", "id"))
        .expr_as(Expr::col(("d", "id")), "document_id")
        .columns(["original_name", "object_path", "sha256", "mime_type"].map(|c| ("v", c)))
        .join_as(
            InnerJoin,
            ("private", "course_attendance_evidence"),
            "e",
            Expr::col(("e", "id"))
                .equals(("a", "target"))
                .and(Expr::col(("e", "source")).eq("academy_scan")),
        )
        .join_as(
            InnerJoin,
            ("public", "course_sessions"),
            "s",
            Expr::col(("s", "id")).equals(("e", "session_id")),
        )
        .join_as(
            InnerJoin,
            ("private", "learning_file_context"),
            "c",
            Expr::col(("c", "id"))
                .equals(("s", "course_run_id"))
                .and(Expr::col(("c", "premium"))),
        )
        .join_as(
            InnerJoin,
            ("private", "academy_course_material_intake"),
            "x",
            Expr::col(("x", "run_id"))
                .equals(("c", "id"))
                .and(Expr::col(("x", "session_id")).equals(("e", "session_id")))
                .and(Expr::col(("x", "version_id")).equals(("e", "version_id")))
                .and(Expr::col(("x", "purpose")).eq("attendance_evidence")),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("x", "version_id"))
                .and(Expr::col(("v", "sha256")).equals(("x", "expected_sha256")))
                .and(Expr::col(("v", "status")).eq("clean"))
                .and(Expr::col(("v", "version")).eq(1)),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            current_document()
                .and(Expr::col(("d", "status")).eq("clean"))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("a", "kind")).eq("attendance_evidence"))
        .and_where(Expr::col(("a", "internal")).not())
        .and_where(
            Expr::col(("c", "manager"))
                .or(Expr::col(("c", "teacher")))
                .or(Expr::col(("c", "client"))),
        )
        .and_where(accepted(Expr::col(("a", "edition"))))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("d", "scope")).eq("personal"))
        .and_where(Expr::col(("d", "kind")).eq("material"))
        .and_where(Expr::col(("d", "owner_id")).equals(("v", "uploaded_by")))
        .and_where(Expr::col(("d", "uploaded_by")).equals(("v", "uploaded_by")))
        .and_where(unfenced())
        .take()
}
