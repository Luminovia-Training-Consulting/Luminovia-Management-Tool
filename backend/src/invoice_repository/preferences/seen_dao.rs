use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn mark_read(
    db: &mut PgConnection,
    resource: &str,
    at: &str,
) -> Result<(), sqlx::Error> {
    let timestamp = Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    let (sql, args) = statement(
        Query::update()
            .table(("private", "invite_seen"))
            .value("read_at", timestamp)
            .and_where(Expr::col("resource_id").eq(uuid(resource)))
            .and_where(Expr::col("read_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
