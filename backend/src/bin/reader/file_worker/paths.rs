//! Storage paths scoped to the pinned request and document version.
use sea_query::JoinType::InnerJoin;
use sea_query::extension::postgres::PgExpr;
use sea_query::{Expr, ExprTrait, Query, SelectStatement};

use super::column;
fn source(table: &'static str) -> SelectStatement {
    Query::select()
        .expr(1)
        .from_as(("private", table), "x")
        .take()
}
fn base() -> SelectStatement {
    Query::select()
        .expr_as(column("d", "id"), "document_id")
        .column(("v", "object_path"))
        .from_as(("private", "file_worker_request"), "a")
        .take()
}
fn licensed(route: &'static str) -> Expr {
    column("a", "route").eq(route).and(
        column("a", "edition")
            .eq("internal")
            .or(column("a", "licensed_read")),
    )
}
fn current_document() -> Expr {
    column("d", "id")
        .equals(("v", "document_id"))
        .and(column("d", "current_version_id").equals(("v", "id")))
        .and(column("d", "status").eq("clean"))
        .and(column("d", "deleted_at").is_null())
}
fn package(kind: &'static str, table: &'static str) -> Expr {
    let source = source(table)
        .and_where(column("x", "version_id").equals(("v", "id")))
        .and_where(column("x", "run_id").equals(("a", "run_id")))
        .and_where(column("x", "expected_sha256").equals(("a", "digest")))
        .and_where(column("x", "published_at").is_not_null())
        .and_where(column("x", "withdrawn_at").is_null())
        .take();
    column("a", "kind").eq(kind).and(Expr::exists(source))
}
pub(super) fn learning_path() -> SelectStatement {
    let peer = source("lms_peer_entries")
        .and_where(column("x", "run_id").equals(("a", "run_id")))
        .and_where(column("x", "round_number").equals(("a", "round_number")))
        .and_where(column("x", "attachment_version").equals(("v", "id")))
        .and_where(column("x", "user_id").equals(("d", "owner_id")))
        .take();
    let upload = source("learning_portfolio_uploads")
        .and_where(column("x", "version_id").equals(("v", "id")))
        .and_where(column("x", "expected_sha256").equals(("a", "digest")))
        .take();
    let portfolio = column("d", "kind")
        .eq("portfolio_evidence")
        .and(Expr::exists(upload))
        .and(
            column("a", "kind")
                .eq("portfolio_evidence")
                .and(column("a", "run_id").is_null())
                .and(column("a", "round_number").is_null())
                .or(column("a", "kind")
                    .eq("peer_feedback")
                    .and(Expr::exists(peer))),
        );
    let packages = column("d", "kind")
        .equals(("a", "kind"))
        .and(column("a", "round_number").is_null())
        .and(
            package("scorm_package", "course_scorm_packages")
                .or(package("h5p_package", "course_h5p_packages")),
        );
    base()
        .columns([
            ("v", "scanner_version"),
            ("a", "edition"),
            ("f", "operation_fence"),
            ("f", "storage_fence"),
        ])
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            column("v", "id")
                .equals(("a", "version_id"))
                .and(column("v", "sha256").equals(("a", "digest")))
                .and(column("v", "status").eq("clean"))
                .and(column("v", "scanner_version").is_not_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            current_document().and(column("d", "scope").eq("personal")),
        )
        .join_as(
            InnerJoin,
            ("private", "file_worker_fence_facts"),
            "f",
            column("f", "document_id").equals(("d", "id")),
        )
        .and_where(licensed("learning_file_storage_path"))
        .and_where(portfolio.or(packages))
        .take()
}
pub(super) fn submission_path() -> SelectStatement {
    let storage_path = column("d", "owner_id")
        .cast_as("text")
        .concatenate("/")
        .concatenate(column("d", "id").cast_as("text"))
        .concatenate("/")
        .concatenate(column("v", "id").cast_as("text"));
    base()
        .columns([("f", "operation_fence"), ("f", "storage_fence")])
        .join_as(
            InnerJoin,
            ("private", "course_submissions"),
            "s",
            column("s", "run_id")
                .equals(("a", "run_id"))
                .and(column("s", "version_id").equals(("a", "version_id")))
                .and(column("s", "withdrawn_at").is_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            column("v", "id")
                .equals(("s", "version_id"))
                .and(column("v", "status").eq("clean"))
                .and(column("v", "version").eq(1))
                .and(column("v", "sha256").equals(("s", "expected_sha256"))),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            current_document().and(column("d", "kind").eq("participant_submission")),
        )
        .join_as(
            InnerJoin,
            ("private", "file_worker_fence_facts"),
            "f",
            column("f", "document_id").equals(("d", "id")),
        )
        .and_where(licensed("course_submission_storage_path"))
        .and_where(column("v", "object_path").eq(storage_path))
        .take()
}
pub(super) fn wiki_path() -> SelectStatement {
    let allocated = |table| {
        Expr::exists(
            source(table)
                .and_where(column("x", "document_id").equals(("d", "id")))
                .take(),
        )
    };
    let pending = source("company_invoice_intakes")
        .and_where(column("x", "document_id").equals(("d", "id")))
        .and_where(column("x", "status").eq("pending"))
        .take();
    let version = |table| {
        source(table)
            .join_as(
                InnerJoin,
                ("public", "document_versions"),
                "y",
                column("y", "id").equals(("x", "version_id")),
            )
            .and_where(column("y", "document_id").equals(("d", "id")))
            .take()
    };
    let intake = version("academy_course_material_intake")
        .and_where(column("x", "purpose").is_in([
            "student_exam",
            "exam_staff",
            "attendance_evidence",
        ]))
        .take();
    base()
        .expr_as(
            allocated("support_attachments")
                .or(allocated("file_worker_website_attachments"))
                .or(allocated("accounting_customer_invoices"))
                .or(allocated("accounting_customer_credit_notes"))
                .or(Expr::exists(pending)),
            "allocated",
        )
        .expr_as(
            column("a", "edition")
                .ne("internal")
                .and(Expr::exists(version("course_exam_documents")).or(Expr::exists(intake))),
            "academy_evidence",
        )
        .join_as(
            InnerJoin,
            ("private", "wiki_revision_attachments"),
            "w",
            column("w", "id")
                .equals(("a", "attachment_id"))
                .and(column("w", "version_id").equals(("a", "version_id"))),
        )
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            column("v", "id")
                .equals(("w", "version_id"))
                .and(column("v", "status").eq("clean"))
                .and(column("v", "sha256").is_not_null()),
        )
        .join_as(
            InnerJoin,
            ("public", "documents"),
            "d",
            column("d", "id")
                .equals(("v", "document_id"))
                .and(column("d", "deleted_at").is_null())
                .and(column("d", "status").eq("clean"))
                .and(column("d", "scope").eq("personal"))
                .and(column("d", "kind").eq("material")),
        )
        .and_where(column("a", "route").eq("wiki_attachment_storage_path"))
        .take()
}
