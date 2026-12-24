use crate::invoice_repository::builder::{statement, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn remove_subjects(
    db: &mut PgConnection,
    job: &str,
    topics: &[&String],
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::delete()
            .from_table(("private", "lifecycle_subjects"))
            .and_where(Expr::col("job_id").eq(uuid(job)))
            .and_where(uuid_set("topic_id", topics)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
