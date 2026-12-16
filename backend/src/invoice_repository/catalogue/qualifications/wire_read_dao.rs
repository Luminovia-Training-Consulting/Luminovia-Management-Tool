use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, Query};
use sqlx::{PgConnection, postgres::PgRow};

fn time(value: Option<&str>) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}

fn cursor(
    query: &mut sea_query::SelectStatement,
    alias: &'static str,
    at: Option<&str>,
    key: Option<&str>,
) {
    query.cond_where(
        sea_query::Condition::any()
            .add(Expr::val(at).cast_as("text").is_null())
            .add(
                Expr::tuple([Expr::col((alias, "created_at")), Expr::col((alias, "id"))]).lt(
                    Expr::tuple([time(at), Expr::val(key).cast_as("text").cast_as("uuid")]),
                ),
            ),
    );
}

pub(super) async fn teacher(
    db: &mut PgConnection,
    key: Option<&str>,
) -> Result<Option<String>, sqlx::Error> {
    let mut query = Query::select();
    query.expr(text("id")).from(("private", "skill_people"));
    if let Some(key) = key {
        query.cond_where(Expr::col("id").eq(uuid(key)));
    } else {
        query.cond_where(Expr::col("id").eq(Func::cust("auth.uid")));
    }
    let (sql, args) = statement(&query);
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

pub(super) async fn documents(
    db: &mut PgConnection,
    at: Option<&str>,
    key: Option<&str>,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .expr_as(text("id"), "id")
        .expr_as(text("document_id"), "document_id")
        .columns(["original_name", "sha256", "version"])
        .expr_as(text("created_at"), "created_at")
        .from_as(("private", "skill_documents"), "v")
        .order_by(("v", "created_at"), sea_query::Order::Desc)
        .order_by(("v", "id"), sea_query::Order::Desc)
        .limit(limit as u64);
    cursor(&mut query, "v", at, key);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn history(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
    at: Option<&str>,
    key: Option<&str>,
    limit: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("e", "id")).cast_as("text"), "id")
        .columns(["action", "version"])
        .expr_as(text("evidence_id"), "evidence_id")
        .column("verified")
        .expr_as(text("valid_until"), "valid_until")
        .column("basis")
        .expr_as(Expr::col(("e", "created_at")).cast_as("text"), "created_at")
        .column("actor_name")
        .from_as(("private", "skill_log"), "e")
        .and_where(Expr::col("user_id").eq(uuid(user)))
        .and_where(Expr::col("topic_id").eq(uuid(topic)))
        .order_by(("e", "created_at"), sea_query::Order::Desc)
        .order_by(("e", "id"), sea_query::Order::Desc)
        .limit(limit as u64);
    cursor(&mut query, "e", at, key);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn record(
    db: &mut PgConnection,
    user: &str,
    topic: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column(("t", "verified"))
            .expr_as(
                Expr::col(("t", "valid_until")).cast_as("text"),
                "valid_until",
            )
            .column(("t", "version"))
            .expr_as(Expr::col(("e", "id")).cast_as("text"), "id")
            .expr_as(Expr::col(("e", "version_id")).cast_as("text"), "version_id")
            .expr_as(
                Expr::col(("e", "document_id")).cast_as("text"),
                "document_id",
            )
            .column(("e", "original_name"))
            .column(("e", "sha256"))
            .expr_as(Expr::col(("e", "created_at")).cast_as("text"), "created_at")
            .from_as(("private", "skill_choices"), "t")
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
