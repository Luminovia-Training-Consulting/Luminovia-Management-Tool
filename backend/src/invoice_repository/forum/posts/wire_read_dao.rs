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

pub(super) async fn subscribe(db: &mut PgConnection, thread: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "forum_self_subscription"))
            .columns(["thread_id", "user_id"])
            .values_panic([uuid(thread).into(), Func::cust("auth.uid").into()]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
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
