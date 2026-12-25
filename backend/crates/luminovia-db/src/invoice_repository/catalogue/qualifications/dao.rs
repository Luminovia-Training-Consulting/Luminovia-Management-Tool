use crate::invoice_repository::{
    builder::{statement, text, uuid},
    period::Cursor,
};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn teacher(
    db: &mut PgConnection,
    key: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let id = key
        .map(uuid)
        .unwrap_or_else(crate::invoice_repository::builder::auth_uid);
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .from(("private", "skill_people"))
            .and_where(Expr::col("id").eq(id)),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}
async fn page(
    db: &mut PgConnection,
    mut q: SelectStatement,
    cursor: &Cursor,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    if let (Some(at), Some(key)) = (&cursor.at, &cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col(("s", "created_at")), Expr::col(("s", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(at.clone()).cast_as("text").cast_as("timestamptz"),
                    uuid(key),
                ],
            )),
        );
    }
    let (sql, args) = statement(
        q.order_by(("s", "created_at"), Order::Desc)
            .order_by(("s", "id"), Order::Desc)
            .limit(limit as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn documents(
    db: &mut PgConnection,
    cursor: &Cursor,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let q = Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("document_id"), "document_id")
        .columns(["original_name", "sha256", "version"])
        .expr_as(text("created_at"), "created_at")
        .from_as(("private", "skill_documents"), "s")
        .take();
    page(db, q, cursor, limit).await
}
pub(super) async fn history(
    db: &mut PgConnection,
    cursor: &Cursor,
    user: &str,
    topic: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let q = Query::select()
        .expr_as(text("id"), "id")
        .columns(["action", "version", "verified", "basis", "actor_name"])
        .expr_as(text("evidence_id"), "evidence_id")
        .expr_as(text("valid_until"), "valid_until")
        .expr_as(text("created_at"), "created_at")
        .from_as(("private", "skill_log"), "s")
        .and_where(Expr::col("user_id").eq(uuid(user)))
        .and_where(Expr::col("topic_id").eq(uuid(topic)))
        .take();
    page(db, q, cursor, cursor.limit + 1).await
}
pub(super) async fn record(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select()
        .columns([
            ("t", "verified"),
            ("t", "version"),
            ("e", "original_name"),
            ("e", "sha256"),
        ])
        .expr_as(
            Expr::col(("t", "valid_until")).cast_as("text"),
            "valid_until",
        )
        .take();
    for col in ["id", "version_id", "document_id", "created_at"] {
        q.expr_as(Expr::col(("e", col)).cast_as("text"), col);
    }
    let (sql, args) = statement(
        q.from_as(("private", "skill_choices"), "t")
            .join_as(
                JoinType::LeftJoin,
                ("private", "skill_proofs"),
                "e",
                Expr::col(("t", "user_id"))
                    .equals(("e", "user_id"))
                    .and(Expr::col(("t", "topic_id")).equals(("e", "topic_id"))),
            )
            .and_where(Expr::col(("t", "user_id")).eq(uuid(user)))
            .and_where(Expr::col(("t", "topic_id")).eq(uuid(topic))),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn quota_reached(
    db: &mut PgConnection,
    cutoff: String,
    limit: u64,
) -> Result<bool, sqlx::Error> {
    if limit == 0 {
        return Ok(true);
    }
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::val(true))
            .from(("private", "skill_write_events"))
            .and_where(
                Expr::col("created_at")
                    .gt(Expr::val(cutoff).cast_as("text").cast_as("timestamptz")),
            )
            .limit(1)
            .offset(limit - 1),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
