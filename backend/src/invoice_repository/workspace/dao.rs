use crate::invoice_repository::builder::{statement, text, uuid};
use futures_core::stream::BoxStream;
use sea_query::{Expr, ExprTrait, Query};
use sqlx::{PgConnection, postgres::PgRow};
type Rows<'a, T> = BoxStream<'a, Result<T, sqlx::Error>>;
pub(super) fn times(db: &mut PgConnection) -> Rows<'_, (String, String)> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "ws_course_times")),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) fn feedback(db: &mut PgConnection) -> Rows<'_, (Option<i64>, Option<String>)> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("rating").cast_as("bigint"))
            .column("comment")
            .from(("private", "ws_feedback_facts")),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) async fn draft(
    db: &mut PgConnection,
    pooled: bool,
    request: Option<&str>,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut q = Query::select()
        .expr_as(text("request_id"), "request_id")
        .column("revision")
        .expr_as(text("answers"), "answers")
        .from(("private", "ws_draft"))
        .take();
    if pooled {
        let Some(id) = request else { return Ok(None) };
        q.and_where(Expr::col("request_id").eq(uuid(id)));
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) fn names<'a>(db: &'a mut PgConnection, ids: &[&str]) -> Rows<'a, (String, String)> {
    use sea_query::Order;
    let (sql, args) = statement(
        Query::select()
            .expr(text("course_id"))
            .column("display_name")
            .from(("private", "ws_catalogue_teachers"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "course_id",
                ids,
            ))
            .order_by("course_id", Order::Asc)
            .order_by("display_name", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
pub(super) fn slots<'a>(
    db: &'a mut PgConnection,
    ids: &[&str],
    full: bool,
) -> Rows<'a, (String, String, Option<String>)> {
    let start = if full {
        text("starts_at")
    } else {
        Expr::val(None::<String>).cast_as("text")
    };
    let (sql, args) = statement(
        Query::select()
            .expr(text("course_id"))
            .expr(text("ends_at"))
            .expr(start)
            .from(("private", "ws_catalogue_sessions"))
            .and_where(crate::invoice_repository::builder::uuid_set(
                "course_id",
                ids,
            )),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
