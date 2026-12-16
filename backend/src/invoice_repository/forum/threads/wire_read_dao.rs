use crate::invoice_repository::activity_dao::{business, business_write, wire};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, OnConflict, Order, Query, WithQuery};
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

pub fn metadata_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    static SQL: LazyLock<String> =
        LazyLock::new(|| wire(metadata_statement("", "", 0, 0, String::new())));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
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
            .values_panic([uuid(thread), Func::cust("auth.uid").into()])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
