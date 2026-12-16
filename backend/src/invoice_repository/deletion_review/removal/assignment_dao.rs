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
