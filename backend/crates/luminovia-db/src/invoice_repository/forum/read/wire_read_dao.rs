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
pub(super) fn live_post_threads(
    db: &mut PgConnection,
    keys: Vec<String>,
) -> futures_core::stream::BoxStream<'_, sqlx::Result<String>> {
    let (sql, args) = counts_statement(keys);
    sqlx::query_scalar_with::<_, String, _>(sql, args).fetch(db)
}
fn counts_statement(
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

fn threads() -> SelectStatement {
    projected(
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
    )
}
/// Resolve the thread through its visible metadata grant.
pub(super) async fn thread(
    db: &mut PgConnection,
    key: String,
) -> Result<Option<PgRow>, sqlx::Error> {
    let mut query = threads();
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

fn list_query(archived: bool, category: Option<&str>, search: &str) -> SelectStatement {
    use sea_query::{Func, Order};
    let mut q = threads();
    if !archived {
        q.and_where(Expr::col(("t", "archived")).not());
    }
    if let Some(key) = category {
        q.and_where(Expr::col(("t", "category_id")).eq(uuid(key)));
    }
    if !search.is_empty() {
        let contains = |column: (&'static str, &'static str)| {
            Func::cust("pg_catalog.strpos")
                .arg(Func::lower(Expr::col(column)))
                .arg(Expr::val(search.to_owned()))
                .gt(0)
        };
        let post = Query::select()
            .column(("p", "thread_id"))
            .from_as(("private", "forum_entries"), "p")
            .and_where(Expr::col(("p", "thread_id")).equals(("t", "id")))
            .and_where(Expr::col(("p", "deleted_at")).is_null())
            .and_where(contains(("p", "content_text")))
            .take();
        q.and_where(contains(("t", "title")).or(Expr::exists(post)));
    }
    q.order_by(("t", "pinned"), Order::Desc)
        .order_by(("t", "updated_at"), Order::Desc)
        .order_by(("t", "id"), Order::Asc)
        .limit(200)
        .take()
}
pub(super) async fn list(
    db: &mut PgConnection,
    archived: bool,
    category: Option<&str>,
    search: &str,
) -> Result<Vec<PgRow>, sqlx::Error> {
    let (sql, args) = statement(&list_query(archived, category, search));
    sqlx::query_with(sql, args).fetch_all(db).await
}
#[test]
fn empty_search_skips_entry_scan() {
    let (empty, _) = statement(&list_query(false, None, ""));
    assert!(!empty.0.contains("forum_entries"));
    let (filtered, _) = statement(&list_query(false, Some("category-key"), "hidden-needle"));
    assert!(filtered.0.contains(r#""p"."deleted_at" IS NULL"#));
    assert!(!filtered.0.contains("hidden-needle"));
    assert!(!filtered.0.contains("category-key"));
}

#[test]
fn live_post_stream_uses_one_bound_key_set() {
    let (single, _) = counts_statement(vec!["first".into()]);
    let (batch, args) = counts_statement(vec!["first".into(), "second".into()]);
    assert_eq!(single.0, batch.0);
    assert_eq!(args.0.0.len(), 1);
    assert!(batch.0.contains("forum_live_post_facts"));
}
