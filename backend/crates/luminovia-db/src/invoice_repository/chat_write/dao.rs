//! All reads and writes stay on the transaction's actor-scoped projections.
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Keyword, LockType, Order, Query, UpdateStatement};
use sqlx::{Error, PgConnection};
pub(super) enum Receipt {
    Mention,
    Message,
    Attachment,
}
impl Receipt {
    pub(super) async fn exists(self, db: &mut PgConnection) -> Result<bool, Error> {
        let table = match self {
            Self::Mention => "chat_write_mention_receipt",
            Self::Message => "chat_write_message_receipt",
            Self::Attachment => "chat_write_attached_document",
        };
        let (sql, args) = statement(
            Query::select().expr(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(("private", table))
                    .take(),
            )),
        );
        sqlx::query_scalar_with(sql, args).fetch_one(db).await
    }
}
pub(super) async fn events(
    db: &mut PgConnection,
) -> Result<Vec<(bool, Option<String>, bool)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("protected")
            .expr(text("created_at"))
            .column("same_company")
            .from_as(("private", "chat_write_send_times"), "e")
            .order_by(("e", "created_at"), Order::Desc)
            .limit(30),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn lock_member(
    db: &mut PgConnection,
) -> Result<Option<sqlx::postgres::PgRow>, Error> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "chat_write_lock_members"))
            .and_where(Expr::col("user_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("removed_at").is_null())
            .lock(LockType::Share),
    );
    sqlx::query_with(sql, args).fetch_optional(db).await
}
pub(super) async fn previous(db: &mut PgConnection) -> Result<Vec<String>, Error> {
    let (sql, args) = statement(
        Query::select()
            .distinct()
            .expr(text("user_id"))
            .from(("private", "chat_write_mention_versions")),
    );
    sqlx::query_scalar_with(sql, args).fetch_all(db).await
}
pub(super) async fn mentions(
    db: &mut PgConnection,
    message: &str,
    version: i32,
    users: &[String],
) -> Result<(), Error> {
    if users.is_empty() {
        return Ok(());
    }
    let mut q = Query::insert();
    q.into_table(("private", "chat_write_mention_versions"))
        .columns(["message_id", "version", "user_id"]);
    for user in users {
        q.values_panic([uuid(message), Expr::val(version), uuid(user)]);
    }
    let (sql, args) = statement(&q);
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
fn deletion(at: &str, version: i32, expected: i32) -> UpdateStatement {
    Query::update()
        .table(("private", "chat_write_delete_row"))
        .value("body", "")
        .value("document_id", Expr::Keyword(Keyword::Null))
        .value(
            "deleted_at",
            Expr::val(at.to_owned())
                .cast_as("text")
                .cast_as("timestamptz"),
        )
        .value("content_version", version)
        .and_where(Expr::col("content_version").eq(expected))
        .and_where(Expr::col("deleted_at").is_null())
        .take()
}
pub(super) async fn delete(
    db: &mut PgConnection,
    at: &str,
    version: i32,
    expected: i32,
) -> Result<u64, Error> {
    let (sql, args) = statement(&deletion(at, version, expected));
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected())
}
#[test]
fn deletion_compares_previous_version() {
    let (sql, args) = statement(&deletion("now", 8, 7));
    let sql = sql.0.as_str();
    assert!(sql.contains(r#""content_version" = $3"#));
    assert!(sql.contains(r#"WHERE "content_version" = $4"#));
    assert_eq!(args.0.0[2], sea_query::Value::from(8));
    assert_eq!(args.0.0[3], sea_query::Value::from(7));
    assert!(sql.contains(r#""deleted_at" IS NULL"#));
}
