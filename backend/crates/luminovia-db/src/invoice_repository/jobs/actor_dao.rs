use crate::invoice_repository::builder::statement;
use sea_query::Query;
use sqlx::PgConnection;

pub(super) async fn actor(db: &mut PgConnection) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .columns(["teacher", "manager"])
            .from(("private", "market_actor")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
