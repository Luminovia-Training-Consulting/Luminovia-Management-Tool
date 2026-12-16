use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, Order, Query, SelectStatement, extension::postgres::PgExpr,
};
use sqlx::{PgConnection, postgres::PgRow};

fn search(
    after: Option<&str>,
    include_missing: bool,
    pattern: Option<&str>,
    batch: i32,
) -> SelectStatement {
    let mut q = Query::select()
        .expr_as(text("id"), "id")
        .columns(["label", "secondary"])
        .from(("private", "target_catalogue_fields_v3"))
        .order_by("id", Order::Asc)
        .limit(batch as u64)
        .take();
    if let Some(cursor) = after {
        q.and_where(Expr::col("id").gt(uuid(cursor)));
    }
    if !include_missing {
        q.and_where(Expr::col("label").is_not_null());
    }
    if let Some(p) = pattern {
        let matches = |field: Expr| field.ilike(p.to_owned());
        q.and_where(
            matches(Expr::col("label"))
                .or(matches(Expr::col("secondary")))
                .or(matches(text("id"))),
        );
    }
    q
}
pub(super) async fn page(
    db: &mut PgConnection,
    after: Option<&str>,
    include_missing: bool,
    pattern: Option<&str>,
    batch: i32,
) -> sqlx::Result<Vec<PgRow>> {
    let (sql, args) = statement(&search(after, include_missing, pattern, batch));
    sqlx::query_with(sql, args).fetch_all(db).await
}
#[test]
fn literal_search_is_bound_for_each_column() {
    let (s, _) = statement(&search(Some("cursor"), false, Some(r"%Kurs\_%"), 25));
    assert_eq!(s.0.as_str().matches("ILIKE").count(), 3);
    assert!(!s.0.as_str().contains("Kurs") && !s.0.as_str().contains("cursor"));
    let (s, _) = statement(&search(None, true, None, 256));
    assert!(!s.0.as_str().contains("WHERE"));
}
