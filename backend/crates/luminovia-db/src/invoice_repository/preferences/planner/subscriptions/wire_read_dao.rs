//! Read projection for planner subscriptions.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn list(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(("s", "id")).cast_as("text"), "id")
        .columns([("s", "label"), ("s", "include_private")])
        .expr_as(Expr::col(("s", "expires_at")).cast_as("text"), "expires_at")
        .expr_as(Expr::col(("s", "revoked_at")).cast_as("text"), "revoked_at")
        .column(("s", "version"))
        .expr_as(Expr::col(("s", "created_at")).cast_as("text"), "created_at")
        .from_as(("private", "planner_links"), "s")
        .order_by(("s", "created_at"), Order::Desc)
        .order_by(("s", "id"), Order::Asc)
        .limit(100);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

use crate::invoice_repository::builder::{text, uuid};
use sea_query::ReturningClause;
fn time(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn public() -> ReturningClause {
    Query::returning().exprs([
        text("id"),
        Expr::col("label"),
        Expr::col("include_private"),
        text("expires_at"),
        text("revoked_at"),
        Expr::col("version"),
        text("created_at"),
    ])
}
pub(super) async fn existing(
    db: &mut PgConnection,
    id: Option<&str>,
    client: &str,
) -> Result<Option<PgRow>, sqlx::Error> {
    let by = match id {
        Some(key) => Expr::col("id").eq(uuid(key)),
        None => Expr::col("client_id").eq(uuid(client)),
    };
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .column("version")
            .expr(text("rotation_client_id"))
            .columns([
                "rotation_expected_version",
                "token_hash",
                "label",
                "include_private",
            ])
            .expr(text("expires_at"))
            .expr(text("revoked_at"))
            .expr(text("created_at"))
            .from(("private", "planner_write_links"))
            .and_where(by)
            .lock_exclusive(),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn full(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (s, a) = statement(
        Query::select()
            .expr(Expr::val(true))
            .from(("private", "planner_links"))
            .limit(1)
            .offset(19),
    );
    Ok(sqlx::query_with(s, a).fetch_optional(db).await?.is_some())
}
pub(super) struct Subscription<'a> {
    pub label: &'a str,
    pub token_hash: String,
    pub private: bool,
    pub client: &'a str,
    pub expires: String,
}
pub(super) async fn rotate(
    db: &mut PgConnection,
    id: &str,
    p: Subscription<'_>,
    version: i32,
    next: i32,
    at: String,
) -> Result<Option<PgRow>, sqlx::Error> {
    let (s, a) = statement(
        Query::update()
            .table(("private", "planner_write_links"))
            .value("rotation_client_id", uuid(p.client))
            .value("rotation_expected_version", version)
            .value("label", p.label.to_owned())
            .value("token_hash", p.token_hash)
            .value("include_private", p.private)
            .value("expires_at", time(p.expires))
            .value("revoked_at", Expr::Constant(Option::<String>::None.into()))
            .value("version", next)
            .value("updated_at", time(at))
            .and_where(Expr::col("id").eq(uuid(id)))
            .and_where(Expr::col("version").eq(version))
            .returning(public()),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn create(
    db: &mut PgConnection,
    p: Subscription<'_>,
) -> Result<PgRow, sqlx::Error> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "planner_write_links"))
            .columns([
                "user_id",
                "label",
                "token_hash",
                "include_private",
                "client_id",
                "expires_at",
            ])
            .values_panic([
                crate::invoice_repository::builder::auth_uid(),
                Expr::val(p.label.to_owned()),
                Expr::val(p.token_hash),
                Expr::val(p.private),
                uuid(p.client),
                time(p.expires),
            ])
            .returning(public()),
    );
    sqlx::query_with(s, a).fetch_one(db).await
}
