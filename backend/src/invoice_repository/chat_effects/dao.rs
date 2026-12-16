//! Archive invalidation is limited to the rows inserted by this command.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{CommonTableExpression, Expr, ExprTrait, Func, OnConflict, Query, WithQuery};
use sqlx::{Error, PgConnection};
pub(super) enum Purge {
    Entries,
    Pins,
}
impl Purge {
    pub(super) async fn apply(self, db: &mut PgConnection) -> Result<(), Error> {
        let table = match self {
            Self::Entries => "chat_effect_deleted_entries",
            Self::Pins => "chat_effect_deleted_pins",
        };
        let (sql, args) = statement(Query::delete().from_table(("private", table)));
        sqlx::query_with(sql, args).execute(db).await?;
        Ok(())
    }
}
pub(super) async fn history(db: &mut PgConnection) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "chat_effect_history"))
            .columns(["message_id", "version"])
            .select_from(
                Query::select()
                    .columns(["id", "content_version"])
                    .from(("private", "chat_effect_message"))
                    .take(),
            )
            .expect("two history columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
pub(super) async fn activity(db: &mut PgConnection) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "chat_effect_activity"))
            .columns(["room_id"])
            .select_from(
                Query::select()
                    .column("room_id")
                    .from(("private", "chat_effect_message"))
                    .take(),
            )
            .expect("one activity column")
            .on_conflict(
                OnConflict::column("room_id")
                    .update_column("revision")
                    .to_owned(),
            ),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn hide_query(room: bool, target: &str) -> WithQuery {
    let keys = Query::select()
        .expr(Func::cust("auth.uid"))
        .column("id")
        .from(("private", "messaging_message_keys"))
        .and_where(Expr::col(if room { "room_id" } else { "id" }).eq(uuid(target)))
        .take();
    let mut inserted = CommonTableExpression::new();
    inserted.table_name("inserted").query(
        Query::insert()
            .into_table(("private", "messaging_write_hidden"))
            .columns(["user_id", "message_id"])
            .select_from(keys)
            .expect("two hidden columns")
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .returning_col("message_id")
            .take(),
    );
    let ids = Query::select().column("message_id").from("inserted").take();
    let mut removed = CommonTableExpression::new();
    removed.table_name("removed").query(
        Query::delete()
            .from_table(("private", "chat_effect_hidden_entries"))
            .and_where(Expr::col("message_id").in_subquery(ids.clone()))
            .take(),
    );
    let mut q = WithQuery::new();
    q.cte(inserted)
        .cte(removed)
        .query(Query::select().expr(Expr::exists(ids)).take());
    q
}
pub(super) async fn hide(db: &mut PgConnection, room: bool, target: &str) -> Result<bool, Error> {
    let (sql, args) = statement(&hide_query(room, target));
    sqlx::query_scalar_with(sql, args).fetch_one(db).await
}
#[test]
fn only_newly_hidden_messages_invalidate_archive() {
    for (room, key) in [(true, "room_id"), (false, "id")] {
        let (sql, _) = statement(&hide_query(room, "private-key"));
        assert!(sql.0.contains(&format!("WHERE \"{key}\" =")));
        assert!(!sql.0.contains("private-key"));
        let (_, source) = sql
            .0
            .split_once("IN (")
            .expect("restricted archive removal");
        let projection = source.strip_prefix("SELECT ").unwrap();
        assert!(projection.starts_with(r#""message_id" FROM "inserted")"#));
    }
}
