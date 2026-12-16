use super::{PgConnection, Result};
use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, uuid},
    period,
};
use sea_query::{Expr, OnConflict, Query};
use sqlx::postgres::PgRow;

pub(super) async fn versions(
    db: &mut PgConnection,
    visit: impl FnMut(PgRow) -> Result<()>,
) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .columns(["version", "contract_bound"])
            .from(("private", "reservation_versions"))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}

pub(super) async fn contract(
    db: &mut PgConnection,
    document: &str,
    version: &str,
    org: &str,
    hash: &str,
    shared: bool,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "reservation_contract_binding"))
            .columns([
                "document_id",
                "version_id",
                "organisation_id",
                "expected_sha256",
                "shared_with_company",
            ])
            .values_panic([
                uuid(document),
                uuid(version),
                uuid(org),
                Expr::val(hash),
                Expr::val(shared),
            ]),
    );
    sqlx::query_with(sql, args).execute(&mut *db).await?;
    // The write view is scoped to the current reservation and its binding.
    let (sql, args) = statement(
        Query::update()
            .table(("private", "reservation_contract_document"))
            .value("kind", "organisation_contract"),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn portfolio(db: &mut PgConnection, version: &str, hash: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "reservation_portfolio_binding"))
            .columns(["version_id", "expected_sha256"])
            .values_panic([uuid(version), Expr::val(hash)])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
