//! Worker identity, edition and immutable version projections.
use crate::commands::{setting, setting_uuid};
use sea_query::{
    Expr, ExprTrait, Func,
    JoinType::{InnerJoin, LeftJoin},
    Query, SelectStatement,
    extension::postgres::PgBinOper,
};

pub(super) fn installation(login: &str) -> SelectStatement {
    let now = || Func::cust("pg_catalog.statement_timestamp");
    let matches = Expr::col(("l", "terms"))
        .binary(PgBinOper::CastJsonField, "release_commit")
        .equals(("a", "release_commit"));
    let started = matches
        .clone()
        .and(Expr::col(("l", "starts_at")).lte(now()));
    let active = Expr::col(("l", "expires_at")).gt(now());
    let readable = active.clone().or(Expr::col(("l", "grace_until")).gt(now()));
    let licensed = |limit: Expr| Func::coalesce([started.clone().and(limit), Expr::val(false)]);
    Query::select()
        .column(("i", "edition"))
        .expr_as(licensed(active), "licensed_active")
        .expr_as(licensed(readable), "licensed_read")
        .column(("i", "installation_id"))
        .expr_as(setting("luminovia.file_worker_route"), "route")
        .expr_as(Expr::col(("l", "starts_at")), "licence_starts_at")
        .expr_as(Expr::col(("l", "expires_at")), "licence_expires_at")
        .expr_as(Expr::col(("l", "grace_until")), "licence_grace_until")
        .expr_as(matches, "release_matches")
        .from_as(("private", "installation_identity"), "i")
        .join_as(
            LeftJoin,
            ("private", "installation_verified_licence"),
            "l",
            Expr::col(("l", "installation_id")).equals(("i", "installation_id")),
        )
        .join_as(
            LeftJoin,
            ("private", "academy_course_access"),
            "a",
            Expr::col(("a", "installation_id")).equals(("i", "installation_id")),
        )
        .and_where(Expr::col(("i", "singleton")))
        .and_where(
            Expr::col(("i", "installation_id"))
                .eq(setting_uuid("luminovia.file_worker_installation")),
        )
        .and_where(crate::worker_login::worker_session(login))
        .take()
}

pub(super) fn guards(source: &'static str) -> SelectStatement {
    let retained = Query::select()
        .expr(1)
        .from_as(("private", "organisation_contract_files"), "f")
        .and_where(Expr::col(("f", "document_id")).equals(("v", "document_id")))
        .and_where(Expr::col(("f", "retained_at")).is_not_null())
        .take();
    let linked = |table: &'static str| {
        Expr::exists(
            Query::select()
                .expr(1)
                .from(("public", table))
                .and_where(Expr::col("document_version_id").equals(("v", "id")))
                .take(),
        )
    };
    Query::select()
        .expr_as(Expr::exists(retained), "retained")
        .expr_as(linked("contracts").or(linked("invoices")), "linked")
        .from_as(("private", source), "target")
        .join_as(
            InnerJoin,
            ("public", "document_versions"),
            "v",
            Expr::col(("v", "id")).equals(("target", "id")),
        )
        .take()
}
