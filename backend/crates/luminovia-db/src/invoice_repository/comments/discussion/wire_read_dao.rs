//! Scoped comment reads and row locks.
use crate::invoice_repository::builder::statement;
use sea_query::{Expr, ExprTrait, LockType, Order, Query};
use sqlx::{PgConnection, postgres::PgRow};

pub(super) async fn resource(db: &mut PgConnection) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("archived").not())
            .column("moderator")
            .from(("private", "comment_resource_scope")),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn events(db: &mut PgConnection) -> Result<Vec<Option<String>>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col(("c", "created_at")).cast_as("text"))
            .from_as(("private", "comment_author_times"), "c")
            .order_by(("c", "created_at"), Order::Desc)
            .limit(100),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}

pub(super) async fn current(
    db: &mut PgConnection,
    moderating: bool,
) -> Result<Option<PgRow>, sqlx::Error> {
    let table = if moderating {
        "comment_moderate_row"
    } else {
        "comment_edit_row"
    };
    let (sql, args) = statement(
        Query::select()
            .columns(["version", "body", "hidden", "moderation_reason"])
            .expr_as(Expr::col("deleted_at").is_not_null(), "withdrawn")
            .from(("private", table))
            .lock(LockType::Update),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}

pub(super) async fn page(
    db: &mut PgConnection,
    cursor: super::Cursor,
) -> Result<Vec<PgRow>, sqlx::Error> {
    use crate::invoice_repository::builder::{text, uuid};
    let mut q = Query::select();
    for field in ["id", "author_id", "created_at", "updated_at"] {
        q.expr_as(text(field), field);
    }
    q.columns([
        "author_name",
        "body",
        "version",
        "hidden",
        "withdrawn",
        "moderation_reason",
        "mine",
    ])
    .from_as(("private", "comment_visible"), "c");
    if let (Some(at), Some(key)) = (cursor.at, cursor.key) {
        q.and_where(
            Expr::tuple([Expr::col(("c", "created_at")), Expr::col(("c", "id"))]).lt(Expr::tuple(
                [
                    Expr::val(at).cast_as("text").cast_as("timestamptz"),
                    uuid(&key),
                ],
            )),
        );
    }
    let (sql, args) = statement(
        q.order_by(("c", "created_at"), Order::Desc)
            .order_by(("c", "id"), Order::Desc)
            .limit(u64::try_from(cursor.limit).unwrap_or(0)),
    );
    sqlx::query_with(sql, args).fetch_all(db).await
}

/// Transfer just the eight-character rating header, never full teaching notes.
/// The existing reader view enforces the resource and actor scope.
pub(super) async fn rating_headers(
    db: &mut PgConnection,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    use crate::invoice_repository::builder::text;
    let (sql, args) = statement(
        Query::select()
            .expr(text("author_id"))
            .expr(
                sea_query::Func::cust("left")
                    .arg(Expr::col("body"))
                    .arg(8i32),
            )
            .from(("private", "comment_visible"))
            .and_where(Expr::col("hidden").not())
            .and_where(Expr::col("withdrawn").not())
            .order_by("created_at", Order::Desc)
            .order_by("id", Order::Desc)
            .limit(50001),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
