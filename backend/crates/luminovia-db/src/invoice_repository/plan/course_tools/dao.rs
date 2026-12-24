use crate::invoice_repository::{
    MAX_PAYMENTS, ReadError,
    builder::{statement, uuid_set},
    period,
};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

// Keep the editor check on the outer row so a missing revision or draft
// cannot change the visibility of the curriculum.
pub(super) async fn curriculum(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let latest = Query::select()
        .columns(["version", "content"])
        .from(("private", "materials_revisions"))
        .order_by("version", Order::Desc)
        .limit(1)
        .take();
    let (sql, args) = statement(
        Query::select()
            .expr_as(Expr::col(("p", "version")), "published")
            .expr_as(Expr::col(("p", "content")).cast_as("text"), "active")
            .expr_as(Expr::col(("d", "version")), "draft")
            .expr_as(Expr::col(("d", "content")).cast_as("text"), "proposed")
            .column(("d", "state"))
            .from(("private", "plan_tool_editors"))
            .join_subquery(JoinType::LeftJoin, latest, "p", Expr::val(true))
            .join_as(
                JoinType::LeftJoin,
                ("private", "materials_draft"),
                "d",
                Expr::val(true),
            ),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn available(
    db: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("id").cast_as("text"))
            .from(("private", "plan_tool_shares"))
            .and_where(uuid_set("id", keys)),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn sessions(
    db: &mut PgConnection,
    visit: impl FnMut(PgRow) -> Result<(), ReadError>,
) -> Result<(), ReadError> {
    let (sql, args) = statement(
        Query::select()
            .column("ends_at")
            .from(("private", "plan_tool_sessions"))
            .limit(MAX_PAYMENTS as u64 + 1),
    );
    period::visit_limited(db, sqlx::query_with(sql, args), visit).await
}
