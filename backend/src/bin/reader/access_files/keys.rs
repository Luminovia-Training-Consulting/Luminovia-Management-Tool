//! Request identity pins and the legacy client request document gate.
use crate::commands::{path, setting, setting_uuid};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, Query, SelectStatement, extension::postgres::PgBinOper,
};

pub(super) fn access_file_keys() -> SelectStatement {
    let active_release = Expr::col(("i", "edition"))
        .eq("internal")
        .and(Expr::col(("i", "enabled")))
        .or(Expr::col(("i", "edition")).ne("internal").and(
            Expr::col(("i", "licensed_release"))
                .equals(("i", "installed_release"))
                .and(
                    Expr::col(("i", "starts_at"))
                        .lte(Expr::from(Func::cust("pg_catalog.statement_timestamp"))),
                )
                .and(
                    Expr::from(Func::cust("pg_catalog.statement_timestamp"))
                        .lt(Expr::col(("i", "grace_until"))),
                ),
        ));
    let client_request = Expr::col(("i", "edition"))
        .eq("internal")
        .and(Expr::col(("a", "operational")))
        .and(path().eq("/rpc/client_request_document_access"));
    let other_routes = path().is_in([
        "/rpc/course_document_access",
        "/rpc/course_chat_attachment_access",
        "/rpc/learning_portfolio_evidence_access",
        "/rpc/retained_course_file_access",
    ]);
    Query::select()
        .column(("a", "id"))
        .column(("a", "participant"))
        .column(("a", "operational"))
        .column(("i", "edition"))
        .expr_as(Expr::col(("i", "edition")).eq("internal"), "internal")
        .expr_as(path(), "route")
        .expr_as(setting_uuid("luminovia.access_id"), "target")
        .expr_as(setting_uuid("luminovia.access_version"), "version_key")
        .expr_as(setting_uuid("luminovia.access_org"), "org")
        .expr_as(setting_uuid("luminovia.access_run"), "run_key")
        .expr_as(setting("luminovia.access_kind"), "kind")
        .expr_as(
            Func::cust("NULLIF")
                .arg(setting("luminovia.access_revision"))
                .arg("")
                .cast_as("integer"),
            "revision",
        )
        .expr_as(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", "reader_roles"))
                    .and_where(Expr::col("role").eq("admin"))
                    .take(),
            ),
            "admin",
        )
        .from_as(("private", "reader_identity"), "a")
        .join_as(
            JoinType::CrossJoin,
            ("private", "reader_installation"),
            "i",
            Expr::val(true),
        )
        .and_where(Expr::col(("a", "operational")).or(Expr::col(("a", "participant"))))
        .and_where(client_request.or(active_release.and(other_routes)))
        .take()
}

pub(super) fn access_file_request() -> SelectStatement {
    let verified_version = Query::select()
        .column(("v", "id"))
        .expr_as(Expr::col(("d", "id")), "document_id")
        .column(("v", "object_path"))
        .column(("v", "original_name"))
        .column(("v", "mime_type"))
        .column(("v", "sha256"))
        .from_as(("public", "document_versions"), "v")
        .join_as(
            JoinType::InnerJoin,
            ("public", "documents"),
            "d",
            Expr::col(("d", "id"))
                .equals(("v", "document_id"))
                .and(Expr::col(("d", "kind")).eq("material"))
                .and(Expr::col(("d", "scope")).eq("personal"))
                .and(Expr::col(("d", "deleted_at")).is_null())
                .and(crate::file_receipts::unfenced()),
        )
        .and_where(Expr::col(("v", "status")).eq("clean"))
        .take();
    let finance = crate::reader_scope::grant("finance.gross.read");
    let dashboard = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "dashboard_memberships"), "m")
            .and_where(Expr::col(("m", "organisation_id")).equals(("o", "id")))
            .take(),
    );
    let brief_for_version = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from_as(("private", "client_request_briefs"), "b")
            .from_function(
                Func::cust("pg_catalog.jsonb_array_elements")
                    .arg(Expr::col(("b", "content")).binary(PgBinOper::GetJsonField, "documents")),
                "item",
            )
            .and_where(Expr::col(("b", "request_id")).equals(("r", "id")))
            .and_where(
                Expr::col("item")
                    .binary(PgBinOper::CastJsonField, "version_id")
                    .eq(Expr::col(("a", "version_key")).cast_as("text")),
            )
            .take(),
    );
    Query::select()
        .columns([
            ("v", "id"),
            ("v", "document_id"),
            ("v", "object_path"),
            ("v", "original_name"),
            ("v", "mime_type"),
            ("v", "sha256"),
        ])
        .from_as(("private", "access_file_keys"), "a")
        .join_as(
            JoinType::InnerJoin,
            ("private", "client_course_requests"),
            "r",
            Expr::col(("r", "id")).equals(("a", "target")),
        )
        .join_as(
            JoinType::InnerJoin,
            ("public", "organisations"),
            "o",
            Expr::col(("o", "id"))
                .equals(("r", "organisation_id"))
                .and(Expr::col(("o", "archived_at")).is_null()),
        )
        .join_subquery(
            JoinType::LeftJoin,
            verified_version,
            "v",
            Expr::col(("v", "id")).equals(("a", "version_key")),
        )
        .and_where(Expr::col(("a", "route")).eq("/rpc/client_request_document_access"))
        .and_where(finance.or(dashboard))
        .and_where(brief_for_version)
        .take()
}
