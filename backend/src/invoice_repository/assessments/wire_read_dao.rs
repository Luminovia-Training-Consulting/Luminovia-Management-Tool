use super::super::builder::statement;
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::{Error, PgConnection, Row, postgres::PgRow};

pub(super) async fn submitted(db: &mut PgConnection) -> Result<Option<(String, String)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("submitted_version_id").cast_as("text"))
            .expr(Expr::col("submitted_at").cast_as("text"))
            .from(("private", "assess_exam_results"))
            .and_where(Expr::col("submitted_at").is_not_null()),
    );
    let row = sqlx::query_with(sql, args).fetch_optional(db).await?;
    row.map(|r| Ok((r.try_get(0)?, r.try_get(1)?))).transpose()
}

pub(super) async fn enrolled(db: &mut PgConnection) -> Result<Option<PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "assess_lock_enrolled"))
            .and_where(Expr::col("status").eq(Expr::Constant("enrolled".into())))
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
