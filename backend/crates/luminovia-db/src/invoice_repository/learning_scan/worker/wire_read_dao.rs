use crate::invoice_repository::builder;
use sea_query::{Expr, ExprTrait, InsertStatement, OnConflict, Query};
use sqlx::PgConnection;

pub(super) async fn reclaim_stale_lease(
    db: &mut PgConnection,
    document: &str,
    version: &str,
    cutoff_iso: &str,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::delete()
            .from_table(("private", "learning_worker_lease"))
            .and_where(Expr::col("document_id").eq(builder::uuid(document)))
            .and_where(Expr::col("version_id").eq(builder::uuid(version)))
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

pub(super) async fn release(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::delete()
            .from_table(("private", "learning_worker_lease"))
            .returning(Query::returning().expr(builder::text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

fn acquire_query(document: &str, version: &str) -> InsertStatement {
    Query::insert()
        .into_table(("private", "learning_worker_lease"))
        .columns(["document_id", "version_id"])
        .values_panic([builder::uuid(document), builder::uuid(version)])
        .on_conflict(OnConflict::column("version_id").do_nothing().to_owned())
        .returning(Query::returning().expr(builder::text("id")))
        .take()
}

pub(super) async fn acquire(
    db: &mut PgConnection,
    document: &str,
    version: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = builder::statement(&acquire_query(document, version));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquire_handles_version_id_conflict_without_raising() {
        let (sql, _) = builder::statement(&acquire_query(
            "00000000-0000-0000-0000-000000000001",
            "00000000-0000-0000-0000-000000000002",
        ));
        assert!(sql.0.contains("learning_worker_lease"));
        assert!(sql.0.contains("ON CONFLICT (\"version_id\") DO NOTHING"));
        assert!(sql.0.contains("RETURNING"));
    }
}
