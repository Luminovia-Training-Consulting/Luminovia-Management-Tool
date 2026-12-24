use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn delete_for_job(db: &mut PgConnection, job: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "handoff_write_waiting"))
            .and_where(Expr::col("job_id").eq(uuid(job))),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
