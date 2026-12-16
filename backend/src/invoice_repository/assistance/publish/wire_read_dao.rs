//! Bound publication lookups and replay receipts.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};
use sqlx::PgConnection;

pub(super) async fn revision(
    db: &mut PgConnection,
    draft: &str,
    key: &str,
) -> Result<Option<(Vec<String>, bool, String, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("audience_roles")
            .column("important")
            .expr(text("starts_at"))
            .expr(text("ends_at"))
            .from(("private", "assist_revisions"))
            .and_where(Expr::col("id").eq(uuid(draft)))
            .and_where(Expr::col("announcement_id").eq(uuid(key))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

pub(super) async fn prior(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
) -> Result<Option<(bool, String)>, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(
                Expr::col("payload").eq(Expr::val(signature.to_owned())
                    .cast_as("text")
                    .cast_as("jsonb")),
            )
            .expr(text("result"))
            .from(("private", "assist_edit_requests"))
            .and_where(Expr::col("request_id").eq(uuid(token))),
    );
    sqlx::query_as_with(sql, args).fetch_optional(db).await
}

fn create_statement() -> sea_query::WithQuery {
    use crate::invoice_repository::activity_dao::{business, business_write};
    use sea_query::Func;

    let write = Query::insert()
        .into_table(("private", "assist_edit_notices"))
        .columns(["created_by"])
        .values_panic([Func::cust("auth.uid").into()])
        .returning(Query::returning().exprs([Expr::col("id")]))
        .take();
    let events = business("portal_announcements", "created", Expr::col(("c", "id")));
    business_write(write, events, Some(Query::select().expr(text("id")).take()))
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn announcement_activity_hooks() -> &'static [ActivityHook] {
    use std::sync::LazyLock;

    static SQL: LazyLock<String> =
        LazyLock::new(|| crate::invoice_repository::activity_dao::wire(create_statement()));
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [SQL.as_str()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("private.portal_announcements", "id", "all", &*COMMANDS)]);
    &*HOOKS
}

pub(super) async fn create(db: &mut PgConnection) -> Result<String, sqlx::Error> {
    let (sql, args) = statement(&create_statement());
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
