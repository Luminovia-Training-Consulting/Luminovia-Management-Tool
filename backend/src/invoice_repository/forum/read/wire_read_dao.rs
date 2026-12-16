//! Fixed forum read projections executed in the caller's actor-scoped transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, SelectStatement};
use sqlx::{PgConnection, postgres::PgRow};

fn projected(
    table: &'static str,
    alias: &'static str,
    fields: &[(&'static str, bool)],
) -> SelectStatement {
    let mut query = Query::select();
    for &(field, cast) in fields {
        let column = Expr::col((alias, field));
        if cast {
            query.expr_as(column.cast_as("text"), field);
        } else {
            query.column((alias, field));
        }
    }
    query.from_as(("private", table), alias);
    query
}

/// Resolve only an active post belonging to the requested thread.
pub(super) async fn quote(
    db: &mut PgConnection,
    thread: String,
    post: String,
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("content"), "content")
            .from(("private", "forum_entries"))
            .and_where(Expr::col("thread_id").eq(uuid(&thread)))
            .and_where(Expr::col("id").eq(uuid(&post)))
            .and_where(Expr::col("deleted_at").is_null()),
    );
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

/// Return the bounded chronological page, including withdrawn post metadata.
pub(super) async fn posts(db: &mut PgConnection, key: String) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = projected(
        "forum_entries",
        "p",
        &[
            ("id", true),
            ("thread_id", true),
            ("author_id", true),
            ("author_name", false),
            ("content", true),
            ("created_at", true),
            ("edited_at", true),
            ("deleted_at", true),
            ("version", false),
        ],
    );
    query
        .and_where(Expr::col(("p", "thread_id")).eq(uuid(&key)))
        .order_by(("p", "created_at"), sea_query::Order::Asc)
        .order_by(("p", "id"), sea_query::Order::Asc)
        .limit(500);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

/// Open reports precede recently resolved reports. The caller supplies remaining capacity.
pub(super) async fn reports(
    db: &mut PgConnection,
    open: bool,
    cap: i64,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let mut query = projected(
        "forum_cases",
        "r",
        &[
            ("id", true),
            ("post_id", true),
            ("thread_id", true),
            ("reason", false),
            ("status", false),
            ("reporter_name", false),
            ("created_at", true),
        ],
    );
    let status = Expr::col(("r", "status"));
    if open {
        query
            .and_where(status.eq(Expr::Constant("open".into())))
            .order_by(("r", "created_at"), sea_query::Order::Asc);
    } else {
        query
            .and_where(status.ne(Expr::Constant("open".into())))
            .order_by(("r", "created_at"), sea_query::Order::Desc);
    }
    query
        .order_by(("r", "id"), sea_query::Order::Asc)
        .limit(cap as u64);
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_all(db).await
}

/// Stream one key per live post so the caller can count only visible threads.
pub(super) fn counts_statement(
    keys: Vec<String>,
) -> (sqlx::AssertSqlSafe<String>, sea_query_sqlx::SqlxValues) {
    use sea_query::extension::postgres::PgFunc;
    statement(
        Query::select()
            .expr_as(text("thread_id"), "thread_id")
            .from(("private", "forum_live_post_facts"))
            .and_where(Expr::col("thread_id").eq(PgFunc::any(
                Expr::val(keys).cast_as("text[]").cast_as("uuid[]"),
            ))),
    )
}

/// Resolve the thread through its visible metadata grant.
pub(super) async fn thread(
    db: &mut PgConnection,
    key: String,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut query = projected(
        "forum_thread_facts",
        "t",
        &[
            ("id", true),
            ("title", false),
            ("category_id", true),
            ("category_label_de", false),
            ("category_label_en", false),
            ("owner_id", true),
            ("owner_name", false),
            ("locked", false),
            ("pinned", false),
            ("archived", false),
            ("accepted_post_id", true),
            ("subscribed", false),
            ("created_at", true),
            ("updated_at", true),
        ],
    );
    query
        .column(("forum_visible", "metadata_version"))
        .inner_join(
            ("private", "forum_visible"),
            Expr::col(("forum_visible", "id")).equals(("t", "id")),
        )
        .and_where(Expr::col(("t", "id")).eq(uuid(&key)));
    let (sql, args) = statement(&query);
    sqlx::query_with(sql, args).fetch_optional(db).await
}
