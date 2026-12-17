//! Course file, package progress, and curriculum content projections.
use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

pub(super) fn materials_clean() -> SelectStatement {
    let scoped_package = |table| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", table), "p")
                .join_as(
                    JoinType::InnerJoin,
                    ("private", "materials_course"),
                    "c",
                    Expr::col(("c", "id")).equals(("p", "run_id")),
                )
                .and_where(Expr::col(("p", "version_id")).equals(("v", "id")))
                .take(),
        )
    };
    let deletion = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            Expr::col(("op", "kind"))
                .eq("document")
                .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                .or(Expr::col(("op", "status")).ne("completed").and(
                    Expr::col(("op", "kind"))
                        .eq("account")
                        .and(Expr::col(("op", "target_id")).is_in([
                            Expr::col(("d", "owner_id")),
                            Expr::col(("d", "uploaded_by")),
                        ]))
                        .or(Expr::col(("op", "kind"))
                            .eq("job")
                            .and(Expr::col(("op", "target_id")).equals(("d", "job_id"))))
                        .or(Expr::col(("op", "kind"))
                            .eq("chat_room")
                            .and(Expr::col(("op", "target_id")).equals(("d", "room_id")))),
                )),
        )
        .take();
    let fenced = Query::select()
        .expr(1)
        .from_as(("public", "document_versions"), "dv")
        .join_as(
            JoinType::InnerJoin,
            ("private", "deletion_storage_fences"),
            "fence",
            Expr::col(("fence", "path"))
                .equals(("dv", "object_path"))
                .and(Expr::col(("fence", "bucket")).is_in(["portal-clean", "portal-quarantine"])),
        )
        .and_where(Expr::col(("dv", "document_id")).equals(("d", "id")))
        .take();
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "sha256"),
            ("v", "status"),
            ("v", "mime_type"),
            ("v", "scanner_version"),
        ])
        .expr_as(Expr::col(("d", "status")), "document_status")
        .column(("d", "kind"))
        .from_as(("public", "document_versions"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("v", "id"))),
        )
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(
            scoped_package("course_h5p_packages").or(scoped_package("course_scorm_packages")),
        )
        .and_where(Expr::exists(deletion).not())
        .and_where(Expr::exists(fenced).not())
        .take()
}
pub(super) fn materials_h5p() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "version_id"),
            ("p", "title"),
            ("p", "expected_sha256"),
            ("p", "practice"),
            ("p", "published_at"),
            ("p", "withdrawn_at"),
        ])
        .expr_as(Expr::col(("x", "version_id")), "progress")
        .columns([("x", "completed_at"), ("x", "best_score")])
        .from_as(("private", "course_h5p_packages"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_course"),
            "c",
            Expr::col(("c", "id")).equals(("p", "run_id")),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_h5p_progress"),
            "x",
            Expr::col(("x", "version_id"))
                .equals(("p", "version_id"))
                .and(Expr::col(("x", "user_id")).eq(crate::commands::uid())),
        )
        .and_where(
            Expr::col(("c", "staff")).or(Expr::col(("p", "published_at"))
                .is_not_null()
                .and(Expr::col(("p", "withdrawn_at")).is_null())
                .and(Expr::col(("p", "practice")).or(Expr::col(("c", "premium"))))),
        )
        .take()
}
pub(super) fn materials_scorm() -> SelectStatement {
    Query::select()
        .columns([
            ("p", "version_id"),
            ("p", "title"),
            ("p", "expected_sha256"),
            ("p", "playback"),
            ("p", "lessons"),
            ("p", "published_at"),
            ("p", "withdrawn_at"),
        ])
        .from_as(("private", "course_scorm_packages"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_course"),
            "c",
            Expr::col(("c", "id")).equals(("p", "run_id")),
        )
        .and_where(
            Expr::col(("c", "staff")).or(Expr::col(("p", "published_at"))
                .is_not_null()
                .and(Expr::col(("p", "withdrawn_at")).is_null())
                .and(
                    Expr::col(("p", "playback"))
                        .eq("static")
                        .or(Expr::col(("c", "premium"))),
                )),
        )
        .take()
}
pub(super) fn materials_completed() -> SelectStatement {
    Query::select()
        .columns([("x", "version_id"), ("x", "item_id")])
        .from_as(("private", "course_scorm_progress"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_scorm"),
            "p",
            Expr::col(("p", "version_id")).equals(("x", "version_id")),
        )
        .and_where(Expr::col(("x", "user_id")).eq(crate::commands::uid()))
        .take()
}
pub(super) fn materials_resume() -> SelectStatement {
    Query::select()
        .columns([
            ("x", "version_id"),
            ("x", "item_id"),
            ("x", "revision"),
            ("x", "cmi"),
            ("x", "total_elapsed_cs"),
        ])
        .from_as(("private", "course_scorm_runtime_state"), "x")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_scorm"),
            "p",
            Expr::col(("p", "version_id")).equals(("x", "version_id")),
        )
        .and_where(Expr::col(("x", "user_id")).eq(crate::commands::uid()))
        .and_where(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(("private", "materials_course"))
                .and_where(Expr::col("learner"))
                .and_where(Expr::col("premium"))
                .take(),
        ))
        .take()
}
pub(super) fn materials_revisions() -> SelectStatement {
    Query::select()
        .columns([("r", "version"), ("r", "content"), ("r", "published_at")])
        .from_as(("private", "course_content_revisions"), "r")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_course"),
            "c",
            Expr::col(("c", "id")).equals(("r", "course_run_id")),
        )
        .and_where(
            Expr::col(("c", "staff")).or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "course_enrolments"), "e")
                    .and_where(Expr::col(("e", "course_run_id")).equals(("c", "id")))
                    .and_where(Expr::col(("e", "user_id")).eq(crate::commands::uid()))
                    .and_where(Expr::col(("e", "status")).is_in(["enrolled", "completed"]))
                    .and_where(Expr::col(("e", "course_content_version")).equals(("r", "version")))
                    .take(),
            )),
        )
        .take()
}
pub(super) fn materials_draft() -> SelectStatement {
    Query::select()
        .columns([
            ("d", "version"),
            ("d", "base_version"),
            ("d", "content"),
            ("r", "state"),
            ("r", "publish_at"),
        ])
        .from_as(("private", "course_content_drafts"), "d")
        .join_as(
            JoinType::InnerJoin,
            ("private", "materials_course"),
            "c",
            Expr::col(("c", "id"))
                .equals(("d", "course_run_id"))
                .and(Expr::col(("c", "staff"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "course_curriculum_reviews"),
            "r",
            Expr::col(("r", "run_id"))
                .equals(("d", "course_run_id"))
                .and(
                    Expr::col(("r", "published_version"))
                        .equals(("d", "base_version"))
                        .and(Expr::col(("r", "draft_version")).equals(("d", "version"))),
                ),
        )
        .take()
}
