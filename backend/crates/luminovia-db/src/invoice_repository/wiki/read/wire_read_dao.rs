use crate::invoice_repository::builder::{literal_pattern, statement, text};
use sea_query::{Condition, Expr, ExprTrait, Order, Query, extension::postgres::PgExpr};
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

fn current() -> sea_query::SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .columns(["title", "locale"])
        .expr_as(text("category_id"), "category_id")
        .columns(["category_label_de", "category_label_en"])
        .expr_as(text("owner_id"), "owner_id")
        .columns([
            "owner_name",
            "archived",
            "editor",
            "version",
            "published_version",
        ])
        .expr_as(text("updated_at"), "updated_at")
        .from(("private", "wiki_reader_current"))
        .take()
}

pub(super) async fn list(
    db: &mut PgConnection,
    archived: bool,
    category: Option<&str>,
    locale: &str,
    search: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    use sea_query::{Func, LikeExpr};
    let mut q = current();
    if !archived {
        q.and_where(Expr::col("archived").eq(false));
    }
    if let Some(category) = category {
        q.and_where(
            Expr::col("category_id").eq(crate::invoice_repository::builder::uuid(category)),
        );
    }
    if !locale.is_empty() {
        q.and_where(Expr::col("locale").eq(locale));
    }
    if !search.is_empty() {
        let body = Expr::col("title")
            .concatenate(" ")
            .concatenate(Expr::col("content_text"));
        q.and_where(
            Expr::from(Func::lower(body)).like(LikeExpr::new(literal_pattern(search)).escape('\\')),
        );
    }
    let (sql, args) = statement(
        q.order_by(("wiki_reader_current", "updated_at"), Order::Desc)
            .order_by(("wiki_reader_current", "id"), Order::Asc)
            .limit(200),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn page(db: &mut PgConnection) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(current().expr_as(text("content"), "content"));
    sqlx::query_with(sql, args).fetch_optional(db).await
}
