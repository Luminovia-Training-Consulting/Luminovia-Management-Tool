use super::Selection;
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, LockType, Query};
use sqlx::PgConnection;

pub(super) async fn selected(
    db: &mut PgConnection,
    scope: Selection,
    topic: &str,
) -> Result<bool, sqlx::Error> {
    let table = match scope {
        Selection::Own => "own_expertise_selected",
        Selection::Managed => "catalogue_topics",
    };
    let (sql, args) = statement(
        Query::select()
            .column("topic_id")
            .from(("private", table))
            .and_where(Expr::col("topic_id").eq(uuid(topic))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn state(
    db: &mut PgConnection,
    key: &str,
    topic: &str,
) -> Result<Option<(i32, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .expr_as(Expr::col("evidence_id").cast_as("text"), "evidence_id")
            .from(("private", "deselect_state"))
            .and_where(Expr::col("user_id").eq(uuid(key)))
            .and_where(Expr::col("topic_id").eq(uuid(topic)))
            .lock(LockType::Update),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
