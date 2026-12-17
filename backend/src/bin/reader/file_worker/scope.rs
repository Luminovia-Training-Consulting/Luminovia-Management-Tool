use crate::commands::{setting, setting_uuid};
use sea_query::JoinType::{InnerJoin, LeftJoin};
use sea_query::{Expr, ExprTrait, Func, Query, SelectStatement};

pub(super) const SCAN: [&str; 3] = [
    "start_document_upload_scan",
    "complete_document_upload",
    "record_document_upload_scan_failure",
];
use super::column;
pub(super) fn request() -> SelectStatement {
    let round: Expr = Func::cust("nullif")
        .arg(setting("luminovia.file_worker_round"))
        .arg("")
        .into();
    Query::select()
        .columns([
            ("i", "edition"),
            ("i", "licensed_active"),
            ("i", "licensed_read"),
            ("i", "installation_id"),
            ("i", "route"),
        ])
        .expr_as(
            setting_uuid("luminovia.file_worker_document"),
            "document_id",
        )
        .expr_as(setting_uuid("luminovia.file_worker_version"), "version_id")
        .expr_as(setting_uuid("luminovia.file_worker_lease"), "lease_id")
        .expr_as(setting_uuid("luminovia.file_worker_actor"), "actor_id")
        .expr_as(setting_uuid("luminovia.file_worker_run"), "run_id")
        .expr_as(round.cast_as("integer"), "round_number")
        .expr_as(
            setting_uuid("luminovia.file_worker_attachment"),
            "attachment_id",
        )
        .expr_as(setting("luminovia.file_worker_kind"), "kind")
        .expr_as(setting("luminovia.file_worker_hash"), "digest")
        .expr_as(setting("luminovia.file_worker_verdict"), "verdict")
        .from_as(("private", "file_worker_installation"), "i")
        .take()
}
pub(super) fn fence_facts() -> SelectStatement {
    let target = column("op", "target_id");
    let kind = column("op", "kind");
    let operations = Query::select()
        .expr(1)
        .from_as(("private", "deletion_operations"), "op")
        .and_where(
            kind.clone()
                .eq("document")
                .and(target.clone().equals(("d", "id")))
                .or(column("op", "status").ne("completed").and(
                    kind.clone()
                        .eq("account")
                        .and(
                            target
                                .clone()
                                .is_in([column("d", "owner_id"), column("d", "uploaded_by")]),
                        )
                        .or(kind
                            .clone()
                            .eq("job")
                            .and(target.clone().equals(("d", "job_id"))))
                        .or(kind.eq("chat_room").and(target.equals(("d", "room_id")))),
                )),
        )
        .take();
    let storage = Query::select()
        .expr(1)
        .from_as(("public", "document_versions"), "v")
        .join_as(
            InnerJoin,
            ("private", "deletion_storage_fences"),
            "f",
            column("f", "path")
                .equals(("v", "object_path"))
                .and(column("f", "bucket").is_in(["portal-clean", "portal-quarantine"])),
        )
        .and_where(column("v", "document_id").equals(("d", "id")))
        .take();
    Query::select()
        .expr_as(column("d", "id"), "document_id")
        .expr_as(Expr::exists(operations), "operation_fence")
        .expr_as(Expr::exists(storage), "storage_fence")
        .from_as(("private", "file_worker_request"), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            column("v", "id").equals(("a", "version_id")),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            column("d", "id").equals(("v", "document_id")),
        )
        .and_where(
            column("a", "route")
                .is_in(["deletion_upload_begin", SCAN[0], SCAN[1], SCAN[2]])
                .and(column("a", "document_id").equals(("d", "id")))
                .or(column("a", "route").is_in([
                    "learning_file_storage_path",
                    "course_submission_storage_path",
                    "file_evidence_metadata",
                    "record_evidence_download",
                ])),
        )
        .take()
}
pub(super) fn origin() -> SelectStatement {
    let linked = |table| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from_as(("private", table), "x")
                .and_where(column("x", "version_id").equals(("v", "id")))
                .take(),
        )
    };
    Query::select()
        .columns([("a", "route"), ("a", "verdict"), ("a", "lease_id")])
        .expr_as(column("d", "id"), "document_id")
        .expr_as(column("v", "id"), "version_id")
        .expr_as(column("v", "uploaded_by"), "uploader_id")
        .column(("d", "kind"))
        .expr_as(linked("academy_course_material_intake"), "academy_intake")
        .expr_as(linked("course_submissions"), "course_submission")
        .expr_as(column("p", "expected_sha256"), "portfolio_sha")
        .expr_as(column("s", "expected_sha256"), "scorm_sha")
        .expr_as(column("h", "expected_sha256"), "h5p_sha")
        .expr_as(column("e", "expected_sha256"), "expense_sha")
        .expr_as(
            column("s", "withdrawn_at")
                .is_not_null()
                .or(column("h", "withdrawn_at").is_not_null()),
            "package_withdrawn",
        )
        .from_as(("private", "file_worker_request"), "a")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            column("v", "id")
                .equals(("a", "version_id"))
                .and(column("v", "document_id").equals(("a", "document_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            column("d", "id").equals(("v", "document_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "learning_portfolio_uploads"),
            "p",
            column("p", "version_id").equals(("v", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_scorm_packages"),
            "s",
            column("s", "version_id").equals(("v", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "course_h5p_packages"),
            "h",
            column("h", "version_id").equals(("v", "id")),
        )
        .join_as(
            LeftJoin,
            ("private", "expense_receipt_reservations"),
            "e",
            column("e", "version_id").equals(("v", "id")),
        )
        .and_where(column("a", "route").is_in(SCAN))
        .take()
}
pub(super) fn retained() -> SelectStatement {
    Query::select()
        .column(("f", "document_id"))
        .from_as(("private", "file_worker_origin"), "a")
        .join_as(
            InnerJoin,
            ("private", "organisation_contract_files"),
            "f",
            column("f", "document_id").equals(("a", "document_id")),
        )
        .and_where(column("f", "retained_at").is_not_null())
        .take()
}
pub(super) fn audit_profile() -> SelectStatement {
    Query::select()
        .column(("p", "id"))
        .from_as(("private", "file_worker_request"), "a")
        .join_as(
            InnerJoin,
            ("public", "profiles"),
            "p",
            column("p", "id")
                .equals(("a", "actor_id"))
                .and(column("p", "active")),
        )
        .and_where(column("a", "route").eq("record_admin_file_download"))
        .and_where(column("a", "document_id").is_not_null())
        .take()
}
