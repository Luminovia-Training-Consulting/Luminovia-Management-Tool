use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn rating_exists(
    db: &mut PgConnection,
    run: &str,
    role: &str,
    kind: &str,
    subject: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, values) = statement(
        Query::select()
            .column("id")
            .from(("private", "evaluation_ratings"))
            .and_where(Expr::col("run_id").eq(uuid(run)))
            .and_where(Expr::col("rater_role").eq(role.to_owned()))
            .and_where(Expr::col("subject_kind").eq(kind.to_owned()))
            .and_where(Expr::col("subject_id").eq(uuid(subject)))
            .limit(1),
    );
    Ok(sqlx::query_with(sql, values)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn lock_rating(
    db: &mut PgConnection,
    run: &str,
    role: &str,
    kind: &str,
    subject: &str,
) -> Result<Option<(i32, i32, String)>, sqlx::Error> {
    let (sql, values) = statement(
        Query::select()
            .column("version")
            .expr(Expr::col("score").cast_as("int"))
            .column("comment")
            .from(("private", "evaluation_rating"))
            .and_where(Expr::col("run_id").eq(uuid(run)))
            .and_where(Expr::col("rater_role").eq(role.to_owned()))
            .and_where(Expr::col("subject_kind").eq(kind.to_owned()))
            .and_where(Expr::col("subject_id").eq(uuid(subject)))
            .lock_exclusive(),
    );
    sqlx::query_as_with(sql, values).fetch_optional(db).await
}
