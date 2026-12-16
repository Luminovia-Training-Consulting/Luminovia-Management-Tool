use super::{Cursor, Scan, utc};
use crate::invoice_repository::builder::{statement, text, uuid, uuid_set};
use sea_query::{Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};
fn at(value: String) -> Expr {
    Expr::val(value).cast_as("text").cast_as("timestamptz")
}
fn older(cursor: &Cursor) -> Expr {
    Expr::tuple([Expr::col("created_at"), Expr::col("id")])
        .lt(Expr::tuple([at(utc(cursor.0)), uuid(&cursor.1)]))
}
pub(super) async fn next(
    db: &mut PgConnection,
    scan: &Scan,
    size: usize,
) -> sqlx::Result<Vec<PgRow>> {
    let mut q = Query::select();
    for field in ["id", "resource_id", "created_at", "read_at"] {
        q.expr_as(text(field), field);
    }
    q.column("kind").from_as(("private", "notice_items"), "n");
    if let Some(cursor) = &scan.cursor {
        q.and_where(older(cursor));
    }
    if let Some(until) = scan.until {
        q.and_where(Expr::col("created_at").lte(at(utc(until))));
    }
    if let Some(ids) = &scan.ids {
        q.and_where(uuid_set("id", ids));
    }
    let unread = Expr::col("read_at").is_null();
    if scan.unread {
        q.and_where(unread);
    } else if let Some(before) = &scan.before {
        q.and_where(unread.or(older(before)));
    }
    let (sql, args) = statement(
        q.order_by(("n", "created_at"), Order::Desc)
            .order_by(("n", "id"), Order::Desc)
            .limit(size as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn busy(
    db: &mut PgConnection,
    end: String,
    now: String,
) -> sqlx::Result<Vec<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from_as(("private", "notice_busy"), "b")
            .and_where(Expr::col("starts_at").lt(at(end)))
            .and_where(Expr::col("ends_at").gt(at(now)))
            .order_by(("b", "starts_at"), Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
