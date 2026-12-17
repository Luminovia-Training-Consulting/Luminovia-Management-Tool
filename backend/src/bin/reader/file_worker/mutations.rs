use sea_query::{Expr, ExprTrait, JoinType, Query, SelectStatement};

fn exists(query: SelectStatement) -> Expr {
    Expr::exists(query)
}

pub(super) fn writes() -> Vec<(&'static str, SelectStatement, &'static str)> {
    let installation = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "file_worker_installation"), "a")
        .and_where(Expr::col(("a", "route")).eq("complete_document_upload"))
        .and_where(Expr::col(("a", "licensed_active")))
        .and_where(
            Expr::col(("a", "installation_id"))
                .equals(("installation_identity", "installation_id")),
        )
        .take();
    let begin = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "file_worker_request"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("a", "version_id"))
                .and(Expr::col(("v", "document_id")).equals(("a", "document_id"))),
        )
        .and_where(Expr::col(("a", "route")).eq("deletion_upload_begin"))
        .and_where(Expr::col(("a", "document_id")).equals(("documents", "id")))
        .take();

    let end_lease = Expr::col(("a", "route"))
        .eq("deletion_upload_end")
        .and(Expr::col(("a", "lease_id")).equals(("deletion_upload_leases", "id")));
    let begin_lease = Expr::col(("a", "route"))
        .eq("deletion_upload_begin")
        .and(Expr::col(("a", "document_id")).equals(("deletion_upload_leases", "document_id")))
        .and(Expr::col(("a", "version_id")).equals(("deletion_upload_leases", "version_id")));
    let active_lease = Expr::col(("a", "route"))
        .is_in(super::scope::SCAN)
        .and(Expr::col(("a", "lease_id")).equals(("deletion_upload_leases", "id")))
        .and(Expr::col(("a", "document_id")).equals(("deletion_upload_leases", "document_id")))
        .and(Expr::col(("a", "version_id")).equals(("deletion_upload_leases", "version_id")));
    let lease = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "file_worker_request"), "a")
        .and_where(end_lease.or(begin_lease).or(active_lease))
        .take();

    let uploaders = Query::select()
        .column("uploader_id")
        .from(("private", "file_worker_origin"))
        .take();
    let lease_exists = || {
        exists(
            Query::select()
                .expr(1)
                .from(("private", "file_worker_lease"))
                .take(),
        )
    };
    let scan_document = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "file_worker_origin"), "a")
        .and_where(Expr::col(("a", "document_id")).equals(("documents", "id")))
        .and_where(Expr::col(("a", "version_id")).equals(("documents", "current_version_id")))
        .and_where(lease_exists())
        .take();

    let scan_version = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "file_worker_origin"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("a", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("a", "version_id")))
                .and(Expr::col(("d", "deleted_at")).is_null()),
        )
        .and_where(Expr::col(("a", "version_id")).equals(("document_versions", "id")))
        .and_where(Expr::col(("a", "uploader_id")).equals(("document_versions", "uploaded_by")))
        .and_where(Expr::col(("a", "academy_intake")).not())
        .and_where(Expr::col(("a", "course_submission")).not())
        .and_where(
            Expr::col(("a", "kind"))
                .ne("invoice")
                .or(Expr::col(("a", "route")).ne("complete_document_upload")),
        )
        .and_where(lease_exists())
        .take();

    let clean_audit = Expr::col(("a", "verdict")).eq("clean").and(
        Expr::col(("audit_events", "action"))
            .is_in(["document.format_validated", "document.scan_clean"]),
    );
    let rejected_audit = Expr::col(("a", "verdict"))
        .eq("rejected")
        .and(Expr::col(("audit_events", "action")).eq("document.scan_rejected"));
    let scan_audit = Query::select()
        .expr(Expr::val(1))
        .from_as(("private", "file_worker_origin"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("a", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("a", "version_id")))
                .and(Expr::col(("d", "status")).equals(("a", "verdict"))),
        )
        .and_where(Expr::col(("a", "uploader_id")).equals(("audit_events", "actor_id")))
        .and_where(Expr::col(("a", "document_id")).equals(("audit_events", "resource_id")))
        .and_where(clean_audit.or(rejected_audit))
        .and_where(lease_exists())
        .take();

    vec![
        (
            "lock_installation",
            Query::select()
                .column("singleton")
                .from(("private", "installation_identity"))
                .and_where(Expr::col("singleton"))
                .and_where(Expr::col("edition").ne("internal"))
                .and_where(exists(installation))
                .take(),
            "select,update(singleton)",
        ),
        (
            "begin_document",
            Query::select()
                .column("id")
                .from(("public", "documents"))
                .and_where(exists(begin))
                .take(),
            "select,update(id)",
        ),
        (
            "lease",
            Query::select()
                .columns(["id", "document_id", "version_id"])
                .from(("private", "deletion_upload_leases"))
                .and_where(exists(lease))
                .take(),
            "select,update(id),insert(document_id,version_id),delete",
        ),
        (
            "profile",
            Query::select()
                .column("id")
                .from(("public", "profiles"))
                .and_where(Expr::col("active"))
                .and_where(Expr::col("id").in_subquery(uploaders))
                .take(),
            "select,update(id)",
        ),
        (
            "scan_document",
            Query::select()
                .columns(["id", "status"])
                .from(("public", "documents"))
                .and_where(Expr::col("deleted_at").is_null())
                .and_where(exists(scan_document))
                .take(),
            "select,update(status)",
        ),
        (
            "scan_version",
            Query::select()
                .columns(["id", "status", "sha256", "scanner_version"])
                .from(("public", "document_versions"))
                .and_where(exists(scan_version))
                .take(),
            "select,update(status,sha256,scanner_version)",
        ),
        (
            "scan_audit",
            Query::select()
                .columns(["actor_id", "action", "resource_id"])
                .from(("public", "audit_events"))
                .and_where(exists(scan_audit))
                .take(),
            "insert",
        ),
    ]
}
