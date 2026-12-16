use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn clear(db: &mut PgConnection, registration: &str) -> Result<(), sqlx::Error> {
    let (sql, values) = crate::invoice_repository::builder::statement(
        Query::delete()
            .from_table(("private", "launch_consume_expire"))
            .and_where(
                Expr::col("registration_id")
                    .eq(crate::invoice_repository::builder::uuid(registration)),
            ),
    );
    sqlx::query_with(sql, values).execute(db).await?;
    Ok(())
}
