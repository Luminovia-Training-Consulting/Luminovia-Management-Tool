use crate::invoice_repository::builder;
use sea_query::Query;
use sqlx::PgConnection;

pub(super) async fn release(db: &mut PgConnection) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::delete()
            .from_table(("private", "learning_worker_lease"))
            .returning(Query::returning().expr(builder::text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn acquire(
    db: &mut PgConnection,
    document: &str,
    version: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = builder::statement(
        Query::insert()
            .into_table(("private", "learning_worker_lease"))
            .columns(["document_id", "version_id"])
            .values_panic([builder::uuid(document), builder::uuid(version)])
            .returning(Query::returning().expr(builder::text("id"))),
    );
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
