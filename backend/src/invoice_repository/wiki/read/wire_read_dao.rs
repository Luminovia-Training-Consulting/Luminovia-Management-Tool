use crate::invoice_repository::builder::{statement, text};
use sea_query::{Condition, Expr, ExprTrait, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn visible(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let membership = Query::select()
        .column("organisation_id")
        .from(("private", "dashboard_memberships"))
        .to_owned();
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "wiki_reader_pages"))
            .cond_where(
                Condition::any()
                    .add(Expr::col("org_key").is_null())
                    .add(Expr::col("org_key").in_subquery(membership)),
            ),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn attachments(
    db: &mut PgConnection,
) -> Result<Vec<(String, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("version_id"))
            .column("name")
            .from(("private", "wiki_reader_attachments"))
            .order_by("name", Order::Asc)
            .order_by("id", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn templates(
    db: &mut PgConnection,
) -> Result<Vec<(String, String, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .column("archived")
            .from(("private", "wiki_reader_templates"))
            .order_by("title", Order::Asc)
            .order_by("id", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}

pub(super) async fn choices(db: &mut PgConnection) -> Result<Vec<(String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .column("title")
            .from(("private", "wiki_reader_templates"))
            .order_by("title", Order::Asc)
            .order_by("id", Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
