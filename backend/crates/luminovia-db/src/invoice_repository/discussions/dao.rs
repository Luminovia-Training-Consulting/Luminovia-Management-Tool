//! All reads remain scoped by the discussion context on the caller's connection.
use crate::invoice_repository::{
    ReadError,
    builder::{statement, text},
    chat_history::seek,
    period::Cursor,
};
use sea_query::{Expr, ExprTrait, JoinType, OnConflict, Order, Query};
use sqlx::{Error, PgConnection, postgres::PgRow};

pub(super) async fn rooms(db: &mut PgConnection) -> Result<Vec<(String, String, bool)>, Error> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .columns(["title", "can_post"])
            .from_as(("private", "discussion_rooms"), "r")
            .order_by(("r", "title"), Order::Asc)
            .order_by(("r", "id"), Order::Asc),
    );
    sqlx::query_as_with(sql, args).fetch_all(db).await
}
pub(super) async fn page(db: &mut PgConnection, cursor: &Cursor) -> Result<Vec<PgRow>, ReadError> {
    let mut q = Query::select();
    for name in ["id", "room_id", "sender_id", "created_at", "deleted_at"] {
        q.expr_as(Expr::col(("m", name)).cast_as("text"), name);
    }
    q.columns([
        ("m", "sender_name"),
        ("m", "room_title"),
        ("m", "body"),
        ("f", "name"),
    ])
    .expr_as(Expr::col(("f", "version_id")).cast_as("text"), "version_id")
    .expr_as(
        Expr::col(("f", "size_bytes")).cast_as("bigint"),
        "size_bytes",
    )
    .from_as(("private", "discussion_messages"), "m")
    .join_as(
        JoinType::LeftJoin,
        ("private", "discussion_files"),
        "f",
        Expr::col(("f", "message_id")).equals(("m", "id")),
    );
    seek(&mut q, cursor, false, cursor.limit)?;
    let (sql, args) = statement(&q);
    Ok(sqlx::query_with(sql, args).fetch_all(db).await?)
}

#[derive(Default)]
pub(super) struct Settings {
    pub platform: Option<(bool, i32)>,
    pub company: Option<(bool, i32)>,
}
pub(super) async fn settings(db: &mut PgConnection, company: bool) -> Result<Settings, ReadError> {
    let mut q = Query::select();
    q.columns(["platform", "enabled", "version"])
        .from(("private", "discussion_settings"));
    if !company {
        q.and_where(Expr::col("platform"));
    }
    let (sql, args) = statement(q.limit(3));
    let mut settings = Settings::default();
    for (platform, enabled, version) in sqlx::query_as_with::<_, (bool, bool, i32), _>(sql, args)
        .fetch_all(db)
        .await?
    {
        let slot = if platform {
            &mut settings.platform
        } else {
            &mut settings.company
        };
        if slot.replace((enabled, version)).is_some() {
            return Err(ReadError::Invalid);
        }
    }
    Ok(settings)
}
pub(super) async fn ensure_setting(
    db: &mut PgConnection,
    target: Option<&str>,
) -> Result<(), Error> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "discussion_change"))
            .columns(["organisation_id"])
            .values_panic([Expr::val(target.map(str::to_owned))
                .cast_as("text")
                .cast_as("uuid")])
            .on_conflict(OnConflict::new().do_nothing().to_owned()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}
