use super::{Cursor, DENIED, PgConnection, PgRow, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement, extension::postgres::PgExpr};

pub(super) async fn permissions(db: &mut PgConnection) -> Result<(bool, bool)> {
    let (sql, args) = statement(
        Query::select()
            .columns(["finance", "gross"])
            .from(("private", "analytics_actor")),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn access(
    db: &mut PgConnection,
) -> Result<(bool, bool, Option<String>, bool, bool, bool)> {
    let (sql, args) = statement(
        Query::select()
            .columns([("analytics_actor", "finance"), ("analytics_actor", "gross")])
            .expr(Expr::col(("dashboard_memberships", "organisation_id")).cast_as("text"))
            .columns([
                ("catalogue_actor", "management"),
                ("catalogue_actor", "jobs"),
                ("catalogue_actor", "companies"),
            ])
            .from(("private", "analytics_actor"))
            .cross_join(("private", "catalogue_actor"))
            .left_join(("private", "dashboard_memberships"), Expr::val(true))
            .limit(1),
    );
    sqlx::query_as_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
fn page(q: &mut SelectStatement, relation: &'static str, cursor: &Cursor) {
    if let Some((at, id)) = cursor.at.as_ref().zip(cursor.key.as_ref()) {
        q.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("id")]).lt(Expr::tuple([
                Expr::val(at.clone()).cast_as("text").cast_as("timestamptz"),
                uuid(id),
            ])),
        );
    }
    q.order_by((relation, "created_at"), Order::Desc)
        .order_by((relation, "id"), Order::Desc)
        .limit(cursor.limit as u64 + 1);
}
pub(super) async fn search(
    db: &mut PgConnection,
    customer: bool,
    pattern: String,
    cursor: &Cursor,
) -> Result<Vec<String>> {
    let mut q = Query::select();
    let source = if customer {
        "register_customer"
    } else {
        "register_lecturer"
    };
    q.expr(text("id")).from(("private", source));
    if pattern != "%%" {
        let filter = if customer {
            Expr::col("number")
                .ilike(pattern.clone())
                .or(Expr::col("organisation_name").ilike(pattern))
        } else {
            Expr::col("number").ilike(pattern)
        };
        q.and_where(filter);
    }
    page(&mut q, source, cursor);
    let (sql, args) = statement(&q);
    Ok(sqlx::query_scalar_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn notes(
    db: &mut PgConnection,
    invoice: &str,
    cursor: &Cursor,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .column("reference")
        .expr(text("issued_on"))
        .column("currency")
        .expr(text("amount"))
        .column("reason")
        .expr(text("document_id"))
        .expr(text("document_version_id"))
        .column("document_sha256")
        .expr(text("created_at"))
        .from(("private", "register_notes"))
        .and_where(Expr::col("invoice_id").eq(uuid(invoice)));
    page(&mut q, "register_notes", cursor);
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}
