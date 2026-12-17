use super::Projection;
use crate::commands::{path, setting, setting_uuid, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
#[path = "learning_scan/service.rs"]
mod service;
pub(super) use service::service_views;
pub(super) const PROJECTIONS: &[Projection] = &[
    built_view!("scan_portfolio", scan_portfolio()),
    built_view!("scan_company", scan_company()),
    built_view!("scan_contract", scan_contract()),
];

// Keep document keys as text. A malformed upload pin matches no document.
fn requested_version() -> Expr {
    Expr::col(("d", "id"))
        .cast_as("text")
        .eq(setting("luminovia.scan_doc"))
        .and(
            Expr::col(("v", "id"))
                .cast_as("text")
                .eq(setting("luminovia.scan_version")),
        )
        .and(Expr::col(("d", "deleted_at")).is_null())
        .and(crate::file_receipts::unfenced())
}

fn scan_portfolio() -> SelectStatement {
    let now = || Func::cust("pg_catalog.statement_timestamp");
    let licensed = Expr::col(("i", "licensed_release"))
        .equals(("i", "installed_release"))
        .and(Expr::col(("i", "starts_at")).lte(now()))
        .and(Expr::col(("i", "expires_at")).gt(now()));
    let verified = Expr::col(("v", "status"))
        .eq("clean")
        .and(Expr::col(("v", "sha256")).equals(("x", "expected_sha256")))
        .and(Expr::col(("v", "scanner_version")).is_not_null());
    Query::select()
        .columns(
            [
                "id",
                "scope",
                "kind",
                "owner_id",
                "uploaded_by",
                "room_id",
                "job_id",
                "original_name",
                "mime_type",
                "size_bytes",
                "status",
                "current_version_id",
                "created_at",
            ]
            .map(|field| ("d", field)),
        )
        .column(("x", "expected_sha256"))
        .from_as(("private", "reader_installation"), "i")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_identity"),
            "a",
            Expr::val(true),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "owner_id")).equals(("a", "id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "document_id"))
                .equals(("d", "id"))
                .and(Expr::col(("v", "id")).equals(("d", "current_version_id")))
                .and(Expr::col(("v", "uploaded_by")).equals(("a", "id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("private", "learning_portfolio_uploads"),
            "x",
            Expr::col(("x", "version_id")).equals(("v", "id")),
        )
        .and_where(path().eq("/rpc/learning_portfolio_evidence_upload_status"))
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .and_where(Expr::col(("i", "edition")).eq("internal").or(licensed))
        .and_where(requested_version())
        .and_where(Expr::col(("d", "kind")).eq("portfolio_evidence"))
        .and_where(Expr::col(("d", "status")).ne("clean").or(verified))
        .take()
}

fn scan_company() -> SelectStatement {
    use crate::reader_scope::grant;
    let client = Query::select()
        .expr(1)
        .from(("private", "reader_roles"))
        .and_where(Expr::col("role").eq("client"))
        .take();
    let actor = Query::select()
        .expr_as(setting_uuid("luminovia.scan_company"), "organisation_id")
        .expr_as(Expr::exists(client), "client")
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")))
        .and_where(Expr::col(("i", "edition")).eq("internal"))
        .and_where(path().eq("/rpc/organisation_contract_upload_status"))
        .take();
    let member = Query::select()
        .expr(1)
        .from_as(("private", "dashboard_memberships"), "m")
        .and_where(Expr::col(("m", "organisation_id")).equals(("x", "organisation_id")))
        .take();
    // Client membership is mandatory even when the actor also manages contracts.
    let allowed: Expr = Expr::case(Expr::col(("x", "client")), Expr::exists(member))
        .finally(grant("organisations.manage").and(grant("contracts.manage")))
        .into();
    Query::select()
        .columns([("x", "organisation_id"), ("x", "client")])
        .from_subquery(actor, "x")
        .and_where(allowed)
        .take()
}

fn scan_contract() -> SelectStatement {
    let retained = Expr::col(("f", "retained_at"))
        .is_not_null()
        .and(Expr::col(("d", "status")).eq("clean"))
        .and(Expr::col(("v", "status")).eq("clean"))
        .and(Expr::col(("v", "mime_type")).eq("application/pdf"))
        .and(Expr::col(("v", "version")).eq(1))
        .and(Expr::col(("v", "sha256")).equals(("f", "expected_sha256")))
        .and(crate::file_receipts::current());
    Query::select()
        .expr_as(
            Func::cust("pg_catalog.to_jsonb").arg(Expr::col("d")),
            "document",
        )
        .columns([("v", "status"), ("v", "scanner_version"), ("v", "sha256")])
        .from_as(("private", "scan_company"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "organisation_contract_files"),
            "f",
            Expr::col(("f", "organisation_id")).equals(("a", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id")).equals(("f", "organisation_id")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("f", "document_id"))
                .and(Expr::col(("d", "current_version_id")).equals(("f", "version_id"))),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id"))
                .equals(("f", "version_id"))
                .and(Expr::col(("v", "document_id")).equals(("d", "id"))),
        )
        .and_where(requested_version())
        .and_where(Expr::col(("a", "client")).not().or(
            Expr::col(("f", "shared_with_company")).and(Expr::col(("v", "uploaded_by")).eq(uid())),
        ))
        .and_where(Expr::col(("d", "kind")).eq("organisation_contract"))
        .and_where(
            Expr::col(("d", "status"))
                .ne("clean")
                .and(Expr::col(("o", "archived_at")).is_null())
                .or(retained),
        )
        .take()
}

#[test]
fn upload_status_binds_both_keys_and_respects_client_membership() {
    use sea_query::PostgresQueryBuilder;
    for view in [scan_contract(), scan_portfolio()] {
        let sql = view.to_string(PostgresQueryBuilder);
        for guard in [
            "luminovia.scan_doc",
            "luminovia.scan_version",
            "learning_file_fences",
            "deleted_at",
        ] {
            assert!(sql.contains(guard), "missing upload guard {guard}");
        }
    }
    let company = scan_company().to_string(PostgresQueryBuilder);
    let (client, manager) = company.split_once(" ELSE ").unwrap();
    assert!(client.contains("dashboard_memberships"));
    assert!(manager.contains("organisations.manage") && manager.contains("contracts.manage"));
}
