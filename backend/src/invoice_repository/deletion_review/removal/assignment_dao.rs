use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgQueryResult};
pub(super) async fn clear_release(
    db: &mut PgConnection,
    operation: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "removal_assignment_release"))
            .and_where(Expr::col("operation_id").eq(uuid(operation))),
    );
    sqlx::query_with(sql, args).execute(db).await
}

pub(super) async fn remove_members(
    db: &mut PgConnection,
    lecturer: &str,
    at: &str,
) -> Result<PgQueryResult, sqlx::Error> {
    let timestamp = Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz");
    let (sql, args) = statement(
        Query::update()
            .table(("private", "removal_assignment_members"))
            .value("removed_at", timestamp)
            .and_where(Expr::col("user_id").eq(uuid(lecturer)))
            .and_where(Expr::col("removed_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await
}
