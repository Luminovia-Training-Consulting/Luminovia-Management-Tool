//! Signed support message insertion and its business activity.
use crate::invoice_repository::{
    activity_dao::{business, business_write, wire},
    builder::{statement, uuid},
};
use sea_query::{Expr, Func, Query, WithQuery};
use sqlx::PgConnection;
use std::sync::LazyLock;

fn message_query(key: &str, body: &str, internal: bool) -> WithQuery {
    let mut write = Query::insert();
    write
        .into_table(("private", "assist_update_messages"))
        .columns(["ticket_id", "author_id", "body", "internal"])
        .values_panic([
            uuid(key),
            Func::cust("auth.uid").into(),
            Expr::val(body.to_owned()),
            Expr::val(internal),
        ])
        .returning(Query::returning().expr(Expr::Constant(1.into())));
    business_write(
        write,
        business(
            "support_messages",
            "created",
            uuid(key),
        ),
        None,
    )
}

pub(super) async fn message(
    db: &mut PgConnection,
    key: &str,
    body: &str,
    internal: bool,
) -> Result<(), sqlx::Error> {
    let (sql, args) = statement(&message_query(key, body, internal));
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

fn message_statement() -> &'static str {
    static SQL: LazyLock<String> = LazyLock::new(|| wire(message_query("", "", false)));
    &SQL
}

type ActivityHook = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

pub fn support_activity_hooks() -> &'static [ActivityHook] {
    static COMMANDS: LazyLock<[&str; 1]> = LazyLock::new(|| [message_statement()]);
    static HOOKS: LazyLock<[ActivityHook; 1]> =
        LazyLock::new(|| [("private.support_messages", "ticket_id", "all", &*COMMANDS)]);
    &*HOOKS
}

#[test]
fn signed_message_is_independent_of_input() {
    assert_eq!(
        wire(message_query("example", "O'Brien", true)),
        support_activity_hooks()[0].3[0]
    );
}
