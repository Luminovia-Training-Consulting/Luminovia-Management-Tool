use crate::invoice_repository::builder::statement;
use sea_query::Query;
use sqlx::PgConnection;

pub(super) async fn internal(db: &mut PgConnection) -> Result<Option<bool>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("internal")
            .from(("private", "discussion_poster")),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
