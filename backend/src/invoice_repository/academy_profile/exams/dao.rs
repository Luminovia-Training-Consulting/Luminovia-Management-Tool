use super::super::{DENIED, Result};
use crate::invoice_repository::builder::{statement, text};
use sea_query::{Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn target(db: &mut PgConnection) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "academy_exam_target")),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn candidates(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .column("name")
            .column("version")
            .expr_as(text("created_at"), "created_at")
            .from(("private", "academy_exam_candidates"))
            .order_by(("academy_exam_candidates", "created_at"), Order::Desc)
            .order_by(("academy_exam_candidates", "id"), Order::Asc)
            .limit(50),
    );
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
