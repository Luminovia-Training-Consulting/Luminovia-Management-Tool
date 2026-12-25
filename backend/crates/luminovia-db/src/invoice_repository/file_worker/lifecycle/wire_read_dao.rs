//! File lifecycle statements execute on the worker's existing transaction.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, InsertStatement, JoinType, OnConflict, Query};
use sqlx::PgConnection;

pub(super) async fn guards(
    db: &mut PgConnection,
    document: &str,
) -> Result<Option<(bool, bool, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column(("f", "operation_fence"))
            .column(("f", "storage_fence"))
            .expr(Expr::col(("l", "id")).cast_as("text"))
            .from_as(("private", "file_worker_fence_facts"), "f")
            .join_as(
                JoinType::LeftJoin,
                ("private", "file_worker_lease"),
                "l",
                Expr::col(("l", "document_id")).equals(("f", "document_id")),
            )
            .and_where(Expr::col(("f", "document_id")).eq(uuid(document)))
            .limit(1),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn begin_query(document: &str, version: &str) -> InsertStatement {
    Query::insert()
        .into_table(("private", "file_worker_lease"))
        .columns(["document_id", "version_id"])
        .values_panic([uuid(document), uuid(version)])
        .on_conflict(OnConflict::column("version_id").do_nothing().to_owned())
        .returning(Query::returning().expr(Expr::col("id").cast_as("text")))
        .take()
}

pub(super) async fn begin(
    db: &mut PgConnection,
    document: &str,
    version: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(&begin_query(document, version));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn reclaim_stale_lease(
    db: &mut PgConnection,
    document: &str,
    version: &str,
    cutoff_iso: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "file_worker_lease"))
            .and_where(Expr::col("document_id").eq(uuid(document)))
            .and_where(Expr::col("version_id").eq(uuid(version)))
            .and_where(
                Expr::col("created_at")
                    .lt(Expr::val(cutoff_iso).cast_as("text").cast_as("timestamptz")),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn end(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(Query::delete().from_table(("private", "file_worker_lease")));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn scanning_version(
    db: &mut PgConnection,
    state: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "file_worker_scan_version"))
            .value("status", state),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn scan_document(db: &mut PgConnection, state: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "file_worker_scan_document"))
            .value("status", state),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn retain(db: &mut PgConnection, at: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "file_worker_contract"))
            .value(
                "retained_at",
                Expr::val(at).cast_as("text").cast_as("timestamptz"),
            )
            .and_where(Expr::col("retained_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_handles_version_id_conflict_without_raising() {
        let (sql, _) = statement(&begin_query(
            "00000000-0000-0000-0000-000000000001",
            "00000000-0000-0000-0000-000000000002",
        ));
        assert!(sql.0.contains("file_worker_lease"));
        assert!(sql.0.contains("ON CONFLICT (\"version_id\") DO NOTHING"));
        assert!(sql.0.contains("RETURNING"));
    }
}
