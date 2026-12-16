use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn save_preset(db: &mut PgConnection, key: &str, origin: String) -> Result<u64> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "create_job_sources"))
            .value(
                "training_creation_preset",
                Expr::val(origin).cast_as("text").cast_as("jsonb"),
            )
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
