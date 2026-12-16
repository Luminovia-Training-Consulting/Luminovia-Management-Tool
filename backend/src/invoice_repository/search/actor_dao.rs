use super::super::builder;
use sea_query::Query;
use sqlx::PgConnection;

pub(super) async fn operational(db: &mut PgConnection) -> Result<Option<bool>, sqlx::Error> {
    let (sql, values) = builder::statement(
        Query::select()
            .column("operational")
            .from(("private", "search_actor")),
    );
    sqlx::query_scalar_with(sql, values)
        .fetch_optional(db)
        .await
}
