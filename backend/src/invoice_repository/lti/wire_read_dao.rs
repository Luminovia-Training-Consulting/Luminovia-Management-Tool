use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn registrations(db: &mut PgConnection) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = Query::select();
    q.expr_as(Expr::col(("t", "id")).cast_as("text"), "id");
    for col in [
        "title",
        "active",
        "version",
        "target_uri",
        "ags_enabled",
        "pinned",
        "picker",
        "has_columns",
        "client_id",
        "login_uri",
        "redirect_uri",
        "nrps_enabled",
    ] {
        q.expr(Expr::col(("t", col)));
    }
    q.expr_as(
        Expr::col(("t", "tool_public_key")).cast_as("text"),
        "tool_public_key",
    )
    .expr(Expr::col(("t", "deep_link_uri")))
    .from_as(("private", "placement_visible"), "t")
    .order_by(("t", "title"), Order::Asc)
    .order_by(("t", "id"), Order::Asc);
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_all(db).await
}

pub(super) async fn links(
    db: &mut PgConnection,
) -> Result<Vec<(String, String, String, String)>, sqlx::Error> {
    let mut q = Query::select();
    q.expr(Expr::col(("l", "registration_id")).cast_as("text"))
        .expr(Expr::col(("l", "id")).cast_as("text"))
        .expr(Expr::col(("l", "title")))
        .expr(Expr::col(("l", "target_uri")))
        .from_as(("private", "placement_links"), "l")
        .order_by(("l", "registration_id"), Order::Asc)
        .order_by(("l", "title"), Order::Asc)
        .order_by(("l", "id"), Order::Asc);
    let (sql, args) = statement(&q);
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
