use super::rows::Page;
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, JoinType, Order, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn visible() -> SelectStatement {
    Query::select()
        .expr_as(text("id"), "id")
        .expr_as(text("announcement_id"), "announcement_id")
        .columns([
            "revision",
            "title_de",
            "title_en",
            "body_de",
            "body_en",
            "important",
        ])
        .expr_as(text("starts_at"), "starts_at")
        .expr_as(text("ends_at"), "ends_at")
        .column("time_zone")
        .expr_as(text("published_at"), "published_at")
        .expr_as(text("acknowledged_at"), "acknowledged_at")
        .from_as(("private", "assist_notices"), "v")
        .take()
}
pub(super) async fn one(db: &mut PgConnection, key: &str) -> Result<Option<PgRow>, sqlx::Error> {
    let (sql, args) = statement(visible().and_where(Expr::col("id").eq(uuid(key))));
    sqlx::query_with(sql, args).fetch_optional(db).await
}
async fn batch(
    db: &mut PgConnection,
    mut q: SelectStatement,
    page: &Page,
    alias: &'static str,
    column: &'static str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    if let (Some(at), Some(key)) = (&page.cursor.at, &page.cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col((alias, column)), Expr::col((alias, "id"))]).lt(Expr::tuple([
                Expr::val(at.clone()).cast_as("text").cast_as("timestamptz"),
                uuid(key),
            ])),
        );
    }
    let (sql, args) = statement(
        q.order_by((alias, column), Order::Desc)
            .order_by((alias, "id"), Order::Desc)
            .limit(page.batch() as u64),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn notices(
    db: &mut PgConnection,
    page: &Page,
    pending: bool,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = visible();
    if pending {
        q.and_where(Expr::col("acknowledged_at").is_null());
    }
    batch(db, q, page, "v", "published_at").await
}
fn admin() -> SelectStatement {
    let mut q = Query::select()
        .column(("a", "version"))
        .from_as(("private", "assist_admin"), "a")
        .take();
    for col in ["archived_at", "updated_at", "draft_revision_id"] {
        q.expr_as(Expr::col(("a", col)).cast_as("text"), col);
    }
    q
}
pub(super) async fn record(db: &mut PgConnection, key: &str) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = admin();
    for col in [
        "id",
        "announcement_id",
        "starts_at",
        "ends_at",
        "created_by",
        "created_at",
    ] {
        q.expr_as(Expr::col(("r", col)).cast_as("text"), col);
    }
    for col in [
        "revision",
        "title_de",
        "title_en",
        "body_de",
        "body_en",
        "important",
        "time_zone",
        "audience_roles",
    ] {
        q.column(("r", col));
    }
    let (sql, args) = statement(
        q.expr_as(
            Expr::col(("p", "published_at")).cast_as("text"),
            "published_at",
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assist_revisions"),
            "r",
            Expr::col(("r", "announcement_id")).equals(("a", "id")).and(
                Expr::col(("r", "id"))
                    .equals(("a", "draft_revision_id"))
                    .or(Expr::col(("r", "id")).equals(("a", "published_revision_id"))),
            ),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assist_publications"),
            "p",
            Expr::col(("p", "revision_id"))
                .equals(("r", "id"))
                .and(Expr::col(("p", "revision_id")).equals(("a", "published_revision_id"))),
        )
        .and_where(Expr::col(("a", "id")).eq(uuid(key))),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}
pub(super) async fn admin_list(
    db: &mut PgConnection,
    page: &Page,
    archived: Option<bool>,
    published: Option<bool>,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut q = admin();
    q.expr_as(Expr::col(("a", "id")).cast_as("text"), "id")
        .expr_as(
            Expr::col(("a", "published_revision_id")).cast_as("text"),
            "published_revision_id",
        )
        .columns([("d", "title_de"), ("d", "title_en")])
        .join_as(
            JoinType::InnerJoin,
            ("private", "assist_revisions"),
            "d",
            Expr::col(("d", "id"))
                .equals(("a", "draft_revision_id"))
                .and(Expr::col(("d", "announcement_id")).equals(("a", "id"))),
        )
        .join_as(
            JoinType::LeftJoin,
            ("private", "assist_revisions"),
            "r",
            Expr::col(("r", "id"))
                .equals(("a", "published_revision_id"))
                .and(Expr::col(("r", "announcement_id")).equals(("a", "id"))),
        );
    if page.searching() {
        q.columns([("d", "body_de"), ("d", "body_en")]);
        for (source, target) in [
            ("title_de", "public_title_de"),
            ("title_en", "public_title_en"),
            ("body_de", "public_body_de"),
            ("body_en", "public_body_en"),
        ] {
            q.expr_as(Expr::col(("r", source)), target);
        }
    }
    for (col, flag) in [
        ("archived_at", archived),
        ("published_revision_id", published),
    ] {
        if let Some(flag) = flag {
            let field = Expr::col(("a", col));
            q.and_where(if flag {
                field.is_not_null()
            } else {
                field.is_null()
            });
        }
    }
    batch(db, q, page, "a", "updated_at").await
}
