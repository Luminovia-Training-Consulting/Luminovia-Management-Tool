use super::Receipt;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query};
use sqlx::{Error, PgConnection};
pub(super) fn operations(
    db: &mut PgConnection,
) -> futures_core::stream::BoxStream<'_, Result<Receipt, Error>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("status"))
            .column("kind")
            .expr(text("target_id"))
            .from(("private", "deletion_index_operations"))
            .order_by("created_at", Order::Desc)
            .order_by(("deletion_index_operations", "id"), Order::Asc)
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch(db)
}
fn search(
    cursor: Option<&str>,
    term: String,
    kind: &str,
    limit: u64,
) -> sea_query::SelectStatement {
    let fallback = Func::cust("concat")
        .arg(kind.to_owned())
        .arg(" ")
        .arg(text("id"));
    let label = Func::coalesce([
        Expr::from(Func::cust("nullif").arg(Expr::col("label")).arg("")),
        fallback.into(),
    ]);
    let haystack = Func::lower(Func::cust("concat").arg(label).arg(" ").arg(text("id")));
    let mut q = Query::select();
    q.expr(text("id"))
        .column("label")
        .from(("private", "deletion_index_resources"));
    if let Some(id) = cursor {
        q.and_where(Expr::col("id").gt(uuid(id)));
    }
    q.and_where(Expr::from(Func::cust("strpos").arg(haystack).arg(term)).gt(0))
        .order_by(("deletion_index_resources", "id"), Order::Asc)
        .limit(limit)
        .take()
}
pub(super) async fn resources(
    db: &mut PgConnection,
    cursor: Option<&str>,
    query: String,
    kind: &str,
    limit: u64,
) -> Result<Vec<(String, Option<String>)>, Error> {
    let (sql, args) = statement(&search(cursor, query, kind, limit));
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
#[test]
fn literal_substring_search_does_not_expand_wildcards() {
    let sql = statement(&search(Some("cursor"), "%_".into(), "course", 10))
        .0
        .0;
    assert!(sql.contains("strpos") && sql.contains("nullif"));
    assert!(!sql.contains("cursor") && !sql.contains("%_") && !sql.contains("course"));
}
