use sea_query::{Expr, ExprTrait, Func, JoinType, Query};

/// Authorization for the participant submission branch. The window key pins
/// the complete selected row so a later scan cannot reuse a stale window.
pub(super) fn allowed() -> Expr {
    let window = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "learning_worker_window"), "win")
        .and_where(Expr::col(("win", "version_id")).equals(("w", "version_id")))
        .and_where(Expr::col(("win", "actor")).equals(("w", "actor")))
        .and_where(Expr::col(("win", "run_id")).equals(("w", "run_id")))
        .and_where(
            Expr::col("win")
                .cast_as("text")
                .eq(crate::commands::setting("luminovia.scan_window_key")),
        )
        .and_where(
            Expr::from(Func::cust("clock_timestamp")).gte(
                Expr::from(
                    Func::cust("NULLIF")
                        .arg(crate::commands::setting("luminovia.scan_opens"))
                        .arg(""),
                )
                .cast_as("timestamptz"),
            ),
        )
        .and_where(
            Expr::from(Func::cust("clock_timestamp")).lt(Expr::from(
                Func::cust("NULLIF")
                    .arg(crate::commands::setting("luminovia.scan_closes"))
                    .arg(""),
            )
            .cast_as("timestamptz")),
        )
        .take();

    let deleting = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "deletion_operations"), "op")
            .and_where(
                Expr::col(("op", "kind"))
                    .eq("document")
                    .and(Expr::col(("op", "target_id")).equals(("d", "id")))
                    .or(Expr::col(("op", "kind"))
                        .eq("account")
                        .and(Expr::col(("op", "status")).ne("completed"))
                        .and(Expr::col(("op", "target_id")).is_in([
                            Expr::col(("d", "owner_id")),
                            Expr::col(("d", "uploaded_by")),
                        ]))),
            )
            .take(),
    );
    let fenced = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("public", "document_versions"), "stored")
            .join_as(
                JoinType::InnerJoin,
                ("private", "deletion_storage_fences"),
                "f",
                Expr::col(("f", "path")).equals(("stored", "object_path")),
            )
            .and_where(Expr::col(("stored", "document_id")).equals(("d", "id")))
            .and_where(Expr::col(("f", "bucket")).is_in(["portal-clean", "portal-quarantine"]))
            .take(),
    );

    let paper = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "course_exam_documents"), "p")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("p", "version_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id")).equals(("v", "document_id")),
        )
        .and_where(Expr::col(("p", "id")).eq(crate::commands::setting_uuid("luminovia.scan_paper")))
        .and_where(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and_where(Expr::col(("p", "run_id")).equals(("w", "run_id")))
        .and_where(Expr::col(("p", "audience")).eq("students"))
        .and_where(Expr::col(("p", "removed_at")).is_null())
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .and_where(Expr::col(("v", "sha256")).is_not_null())
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from_as(("public", "document_versions"), "later")
                    .join_as(
                        JoinType::InnerJoin,
                        ("private", "course_exam_documents"),
                        "newer",
                        Expr::col(("newer", "version_id")).equals(("later", "id")),
                    )
                    .and_where(Expr::col(("later", "document_id")).equals(("d", "id")))
                    .and_where(Expr::col(("later", "version")).gt(Expr::col(("v", "version"))))
                    .and_where(Expr::col(("newer", "run_id")).equals(("w", "run_id")))
                    .and_where(Expr::col(("newer", "audience")).eq("students"))
                    .take(),
            )
            .not(),
        )
        .and_where(deleting.not())
        .and_where(fenced.not())
        .take();

    Expr::exists(window).and(
        Expr::col(("w", "assignment_id"))
            .is_not_null()
            .or(Expr::col(("w", "is_exam")).not())
            .or(Expr::exists(paper)),
    )
}
