use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, OnConflict, Order, Query, UpdateStatement, WithQuery,
};
use sqlx::PgConnection;

fn metadata_statement(title: &str, category: &str, next: i32, prior: i32, at: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "forum_edit_metadata"))
        .value("title", title.to_owned())
        .value("category_id", uuid(category))
        .value("metadata_version", next)
        .value(
            "updated_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .and_where(Expr::col("metadata_version").eq(prior))
        .and_where(Expr::val(next).ne(prior))
        .returning_col("metadata_version")
        .take();
    let actor_key = Query::select()
        .column("thread_key")
        .from(("private", "forum_actor"))
        .take();
    let events = business("forum_threads", "updated", actor_key.into());
    business_write(
        write,
        events,
        Some(Query::select().column("metadata_version").take()),
    )
}

fn revised(mut write: UpdateStatement, view: &'static str) -> WithQuery {
    write.returning_all();
    let fields = |alias: &'static str| {
        Expr::from(Func::cust("pg_catalog.to_jsonb").arg(Expr::col(alias)))
            .sub(Expr::Constant("updated_at".into()).cast_as("text"))
            .sub(Expr::Constant("last_seen_at".into()).cast_as("text"))
    };
    let mut events = business("forum_threads", "updated", Expr::col(("c", "id")));
    events
        .join_as(
            JoinType::LeftJoin,
            ("private", view),
            "previous",
            Expr::col(("c", "id")).equals(("previous", "id")),
        )
        .and_where(
            Expr::col(("previous", "id"))
                .is_null()
                .or(fields("c").ne(fields("previous"))),
        );
    business_write(
        write,
        events,
        Some(Query::select().expr(Expr::Constant(1.into())).take()),
    )
}

fn moderate_statement(locked: bool, pinned: bool, archived: bool, at: String) -> WithQuery {
    let write = Query::update()
        .table(("private", "act_forum_moderate_thread"))
        .value("locked", locked)
        .value("pinned", pinned)
        .value("archived", archived)
        .value(
            "updated_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .take();
    revised(write, "act_forum_moderate_thread")
}

fn answer_statement(post: Option<&str>, at: String) -> WithQuery {
    post_statement("act_forum_select_answer", post, at)
}
fn post_statement(view: &'static str, post: Option<&str>, at: String) -> WithQuery {
    let write = Query::update()
        .table(("private", view))
        .value(
            "accepted_post_id",
            Expr::val(post.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid"),
        )
        .value(
            "updated_at",
            Expr::val(at).cast_as("text").cast_as("timestamptz"),
        )
        .take();
    revised(write, view)
}

pub(super) async fn moderate(
    db: &mut PgConnection,
    locked: bool,
    pinned: bool,
    archived: bool,
    at: String,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&moderate_statement(locked, pinned, archived, at));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn answer(
    db: &mut PgConnection,
    post: Option<&str>,
    at: String,
) -> Result<u64, sqlx::Error> {
    let (sql, args) = statement(&answer_statement(post, at));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}

pub(super) async fn update_metadata(
    db: &mut PgConnection,
    title: &str,
    category: &str,
    next: i32,
    prior: i32,
    at: String,
) -> Result<Option<i32>, sqlx::Error> {
    let (sql, args) = statement(&metadata_statement(title, category, next, prior, at));
    sqlx::query_scalar_with(sql, args).fetch_optional(db).await
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn moderation_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| wire(moderate_statement(false, false, false, String::new())));
    SQL.as_str()
}

pub fn answer_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| wire(answer_statement(None, String::new())));
    SQL.as_str()
}

fn cleanup_statement(post: Option<&str>, at: String) -> WithQuery {
    post_statement("act_forum_edit_cleanup", post, at)
}
pub fn forum_cleanup_signature() -> &'static str {
    static SQL: std::sync::LazyLock<String> =
        std::sync::LazyLock::new(|| wire(cleanup_statement(None, String::new())));
    SQL.as_str()
}
pub(in crate::invoice_repository::forum) async fn cleanup(
    db: &mut PgConnection,
    post: Option<&str>,
    at: String,
) -> sqlx::Result<u64> {
    let (s, a) = statement(&cleanup_statement(post, at));
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub fn metadata_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(metadata_statement("", "", 0, 0, String::new())));
    static COMMANDS: LazyLock<[&str; 4]> = LazyLock::new(|| {
        [
            SQL.as_str(),
            moderation_signature(),
            answer_signature(),
            forum_cleanup_signature(),
        ]
    });
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("public.forum_threads", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn replies(
    db: &mut PgConnection,
    thread: &str,
) -> Result<Vec<(String, bool)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(Expr::col("deleted_at").is_null())
            .from_as(("private", "forum_entries"), "p")
            .and_where(Expr::col("thread_id").eq(uuid(thread)))
            .order_by(("p", "created_at"), Order::Asc)
            .order_by(("p", "id"), Order::Asc)
            .limit(500),
    );
    sqlx::query_as_with::<_, (String, bool), _>(sql, args)
        .fetch_all(db)
        .await
}

pub(super) async fn subscribe(db: &mut PgConnection, thread: &str) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "forum_self_subscription"))
            .columns(["thread_id", "user_id"])
            .values_panic([uuid(thread), crate::invoice_repository::builder::auth_uid()])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deleting_a_post_never_uses_the_answer_selection_gate() {
        let cleanup = forum_cleanup_signature();
        assert_ne!(cleanup, answer_signature());
        assert_eq!(wire(cleanup_statement(Some("kept"), "at".into())), cleanup);
        assert!(metadata_activity_hooks()[0].3.contains(&cleanup));
        assert!(cleanup.contains("act_forum_edit_cleanup"));
    }
}
