//! Evidence reads and writes stay on the transaction which verified the current file.
use super::{PgConnection, PgRow, Result, bounded};
use crate::invoice_repository::{
    MAX_PAYMENTS,
    builder::{statement, text, uuid},
};
use sea_query::{
    Expr, ExprTrait, JoinType, LockType, OnConflict, Order, Query, extension::postgres::PgExpr,
};

pub(super) async fn lock_current(
    db: &mut PgConnection,
    version: &str,
    hash: &str,
    size: i64,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .columns([("d", "id"), ("v", "id")])
            .from_as(("private", "block_file_docs"), "d")
            .join_as(
                JoinType::InnerJoin,
                ("private", "block_file_versions"),
                "v",
                Expr::col(("v", "document_id"))
                    .equals(("d", "id"))
                    .and(Expr::col(("v", "id")).equals(("d", "current_version_id"))),
            )
            .and_where(Expr::col(("v", "id")).eq(uuid(version)))
            .and_where(Expr::col(("v", "sha256")).eq(hash))
            .and_where(Expr::col(("v", "size_bytes")).eq(size))
            .lock_with_tables(LockType::Share, ["d", "v"]),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn internal_links(db: &mut PgConnection, org: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["source_key", "external_id", "sha256"])
            .exprs(["document_id", "document_version_id"].map(text))
            .from(("private", "block_internal_links"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn schedule(db: &mut PgConnection, org: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["source_key", "external_id"])
            .expr(text("source"))
            .from(("private", "block_schedule"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .order_by_expr(
                Expr::col("source").cast_json_field("first_date"),
                Order::Asc,
            )
            .order_by("external_id", Order::Asc)
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn plans(
    db: &mut PgConnection,
    org: &str,
    external: &str,
) -> Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .column("source_key")
            .expr(text("source"))
            .from(("private", "block_bind_plan"))
            .and_where(Expr::col("organisation_id").eq(uuid(org)))
            .and_where(Expr::col("external_id").eq(external))
            .limit(2)
            .lock(LockType::Share),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn bind(
    db: &mut PgConnection,
    org: &str,
    source: &str,
    external: &str,
    hash: &str,
    version: &str,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "block_bind_links"))
            .columns([
                "organisation_id",
                "source_key",
                "external_id",
                "sha256",
                "document_version_id",
            ])
            .values_panic([
                uuid(org),
                Expr::val(source),
                Expr::val(external),
                Expr::val(hash),
                uuid(version),
            ])
            .on_conflict(
                OnConflict::columns(["organisation_id", "source_key", "external_id", "sha256"])
                    .update_column("document_version_id")
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn released(
    db: &mut PgConnection,
    job: &str,
    hash: &str,
    version: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("job_id")
            .from(("private", "block_edit_links"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(Expr::col("sha256").eq(hash))
            .and_where(Expr::col("document_version_id").eq(uuid(version)))
            .and_where(Expr::col("release_to_lecturers")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn attach(
    db: &mut PgConnection,
    job: &str,
    hash: &str,
    version: &str,
    release: bool,
) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "block_edit_links"))
            .columns([
                "job_id",
                "sha256",
                "document_version_id",
                "release_to_lecturers",
            ])
            .values_panic([
                uuid(job),
                Expr::val(hash),
                uuid(version),
                Expr::val(release),
            ])
            .on_conflict(
                OnConflict::columns(["job_id", "sha256"])
                    .update_columns(["document_version_id", "release_to_lecturers"])
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn files(db: &mut PgConnection, job: &str) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .column("sha256")
            .exprs(["document_id", "document_version_id"].map(text))
            .columns(["release_to_lecturers", "name"])
            .from(("private", "block_links"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .order_by("name", Order::Asc)
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    bounded(sqlx::query_with(sql, args).fetch_all(db).await?)
}
