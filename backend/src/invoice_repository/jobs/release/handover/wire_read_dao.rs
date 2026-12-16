use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::PgConnection;

pub(super) async fn sessions(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
            .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
            .expr_as(Expr::col(("s", "released_at")).is_not_null(), "released")
            .from_as(("private", "handover_sessions"), "s")
            .and_where(Expr::col(("s", "id")).eq(uuid(key)))
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "ends_at"), Order::Asc)
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn slots(
    db: &mut PgConnection,
    key: &str,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("s", "starts_at")).cast_as("text"), "starts_at")
            .expr_as(Expr::col(("s", "ends_at")).cast_as("text"), "ends_at")
            .from_as(("private", "publication_slots"), "s")
            .and_where(Expr::col(("s", "job_id")).eq(uuid(key)))
            .order_by(("s", "starts_at"), Order::Asc)
            .order_by(("s", "ends_at"), Order::Asc)
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn block(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(bool, bool, Option<String>)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column(("b", "provisional"))
            .column(("b", "authorized_publication"))
            .expr_as(
                Expr::col(("j", "claim_deadline")).cast_as("text"),
                "claim_deadline",
            )
            .from_as(("private", "handover_blocks"), "b")
            .join_as(
                JoinType::InnerJoin,
                ("private", "publication_jobs"),
                "j",
                Expr::col(("j", "id")).equals(("b", "job_id")),
            )
            .and_where(Expr::col(("b", "job_id")).eq(uuid(key))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn receipt(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("r", "payload")).cast_as("text"), "payload")
            .expr_as(Expr::col(("c", "id")).cast_as("text"), "id")
            .column(("c", "status"))
            .from_as(("private", "release_write_actions"), "r")
            .join_as(
                JoinType::InnerJoin,
                ("private", "release_claims_v2"),
                "c",
                Expr::col(("c", "id")).equals(("r", "result")),
            )
            .and_where(Expr::col(("r", "request_id")).eq(uuid(key))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}
