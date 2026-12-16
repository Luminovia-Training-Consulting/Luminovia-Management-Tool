//! Queries for forum posts use the caller's transaction.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, LockType, Query, SelectStatement, TableRef};
use sqlx::PgConnection;

pub(super) async fn staff(db: &mut PgConnection) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "forum_actor"))
            .and_where(Expr::col("staff")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn touch(db: &mut PgConnection, at: &str) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "forum_edit_activity"))
            .value(
                "updated_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            ),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

fn target_query(post: &str) -> SelectStatement {
    Query::select()
        .expr(Expr::col(("p", "thread_id")).cast_as("text"))
        .expr(Expr::col(("p", "author_id")).equals(("a", "id")))
        .column(("a", "moderator"))
        .expr(Expr::col(("p", "deleted_at")).is_not_null())
        .from_as(("private", "forum_entries"), "p")
        .cross_join(TableRef::from(("private", "forum_actor")).alias("a"))
        .and_where(Expr::col(("p", "id")).eq(uuid(post)))
        .to_owned()
}

pub(super) async fn target(
    db: &mut PgConnection,
    post: &str,
) -> Result<Option<(String, bool, bool, bool)>, sqlx::Error> {
    let (sql, args) = statement(&target_query(post));
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn revision_query() -> SelectStatement {
    Query::select()
        .expr(Expr::col("author_id").eq(Func::cust("auth.uid")))
        .column("version")
        .expr(text("content"))
        .expr(Expr::col("deleted_at").is_not_null())
        .from(("private", "forum_lock_post"))
        .lock(LockType::Update)
        .to_owned()
}

pub(super) async fn revision(
    db: &mut PgConnection,
) -> Result<Option<(bool, i32, String, bool)>, sqlx::Error> {
    let (sql, args) = statement(&revision_query());
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn save_revision(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    content: &str,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "forum_new_revision"))
            .columns(["post_id", "version", "editor_id", "previous_content"])
            .values_panic([
                uuid(key).into(),
                version.into(),
                Func::cust("auth.uid").into(),
                Expr::val(content.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb")
                    .into(),
            ]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_and_revision_preserve_scope_and_lock() {
        let (target, _) = statement(&target_query("test-id"));
        assert!(!target.0.contains("test-id"));
        assert!(target.0.contains("CROSS JOIN"));
        assert!(target.0.contains("CAST(CAST($1 AS text) AS uuid)"));
        let (revision, _) = statement(&revision_query());
        assert!(revision.0.ends_with("FOR UPDATE"));
        assert!(!revision.0.contains(" OF "));
    }
}

use crate::invoice_repository::activity_dao::{business, business_write, wire};
use sea_query::WithQuery;
use std::sync::LazyLock;

// The returned ID remains a UUID in the journal and is rendered as text for
// the caller. The data-modifying CTE records the same creation atomically.
fn created(write: impl Into<sea_query::SubQueryStatement>, kind: &'static str) -> WithQuery {
    business_write(
        write,
        business(kind, "created", Expr::col(("c", "id"))),
        Some(Query::select().expr(text("id")).take()),
    )
}

fn post_statement(
    thread: &str,
    client: &str,
    source: &str,
    content_text: &str,
    hash: &str,
) -> WithQuery {
    created(
        Query::insert()
            .into_table(("private", "forum_new_post"))
            .columns([
                "thread_id",
                "author_id",
                "client_id",
                "content",
                "content_text",
                "request_hash",
            ])
            .values_panic([
                uuid(thread).into(),
                Func::cust("auth.uid").into(),
                uuid(client).into(),
                Expr::val(source.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb")
                    .into(),
                Expr::val(content_text.to_owned()).into(),
                Expr::val(hash.to_owned()).into(),
            ])
            .returning_col("id")
            .take(),
        "forum_posts",
    )
}

fn thread_statement(category: &str, title: &str) -> WithQuery {
    created(
        Query::insert()
            .into_table(("private", "forum_new_thread"))
            .columns(["category_id", "title", "owner_id"])
            .values_panic([
                uuid(category).into(),
                Expr::val(title.to_owned()).into(),
                Func::cust("auth.uid").into(),
            ])
            .returning_col("id")
            .take(),
        "forum_threads",
    )
}

pub(super) async fn insert_post(
    db: &mut PgConnection,
    thread: &str,
    client: &str,
    doc: &super::super::document::Document,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&post_statement(
        thread,
        client,
        &doc.source,
        &doc.text,
        &doc.hash,
    ));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

pub(super) async fn insert_thread(
    db: &mut PgConnection,
    category: &str,
    title: &str,
) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&thread_statement(category, title));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

/// The installer derives the signed commands from the runtime builders.
pub fn forum_creation_hooks() -> &'static [ActivityHook] {
    static POST_SQL: LazyLock<String> = LazyLock::new(|| wire(post_statement("", "", "", "", "")));
    static THREAD_SQL: LazyLock<String> = LazyLock::new(|| wire(thread_statement("", "")));
    static POSTS: LazyLock<[&str; 1]> = LazyLock::new(|| [POST_SQL.as_str()]);
    static THREADS: LazyLock<[&str; 1]> = LazyLock::new(|| [THREAD_SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 2]> = LazyLock::new(|| {
        [
            ("public.forum_posts", "id", "all", &*POSTS),
            ("public.forum_threads", "id", "all", &*THREADS),
        ]
    });
    &*HOOKS
}
