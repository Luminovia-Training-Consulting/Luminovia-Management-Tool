use super::Projection;
use crate::commands::{setting, uid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query, SelectStatement};
#[path = "learning_scan/service.rs"]
mod service;
pub(super) use service::service_views;
pub(super) const PROJECTIONS: &[Projection] = &[
    Projection::new(
        "scan_portfolio",
        r#"select d.id,d.scope,d.kind,d.owner_id,d.uploaded_by,d.room_id,d.job_id,d.original_name,d.mime_type,d.size_bytes,d.status,d.current_version_id,d.created_at,x.expected_sha256
 from private.reader_installation i cross join private.reader_identity a join public.documents d on d.owner_id=a.id
 join public.document_versions v on v.document_id=d.id and v.id=d.current_version_id and v.uploaded_by=a.id
 join private.learning_portfolio_uploads x on x.version_id=v.id
 where current_setting('request.path',true)='/rpc/learning_portfolio_evidence_upload_status'
 and (a.operational or a.participant) and (i.edition='internal' or (i.licensed_release=i.installed_release and i.starts_at<=statement_timestamp() and statement_timestamp()<i.expires_at))
 and d.id::text=current_setting('luminovia.scan_doc',true) and v.id::text=current_setting('luminovia.scan_version',true)
 and d.kind='portfolio_evidence' and d.deleted_at is null and not exists(select from private.learning_file_fences f where f.id=d.id)
 and (d.status<>'clean' or (v.status='clean' and v.sha256=x.expected_sha256 and v.scanner_version is not null))"#,
    ),
    Projection::new(
        "scan_company",
        r#"select x.* from (
 select nullif(current_setting('luminovia.scan_company',true),'')::uuid organisation_id,exists(select from private.reader_roles where role='client') client
 from private.reader_identity a cross join private.reader_installation i where a.operational and i.edition='internal'
 and current_setting('request.path',true)='/rpc/organisation_contract_upload_status') x
 where case when x.client then exists(select from private.dashboard_memberships m where m.organisation_id=x.organisation_id)
 else exists(select from private.reader_grants where permission='organisations.manage') and exists(select from private.reader_grants where permission='contracts.manage') end"#,
    ),
    built_view!("scan_contract", scan_contract()),
];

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
        .and_where(
            Expr::col(("d", "id"))
                .cast_as("text")
                .eq(setting("luminovia.scan_doc")),
        )
        .and_where(
            Expr::col(("v", "id"))
                .cast_as("text")
                .eq(setting("luminovia.scan_version")),
        )
        .and_where(Expr::col(("a", "client")).not().or(
            Expr::col(("f", "shared_with_company")).and(Expr::col(("v", "uploaded_by")).eq(uid())),
        ))
        .and_where(Expr::col(("d", "kind")).eq("organisation_contract"))
        .and_where(Expr::col(("d", "deleted_at")).is_null())
        .and_where(crate::file_receipts::unfenced())
        .and_where(
            Expr::col(("d", "status"))
                .ne("clean")
                .and(Expr::col(("o", "archived_at")).is_null())
                .or(retained),
        )
        .take()
}
