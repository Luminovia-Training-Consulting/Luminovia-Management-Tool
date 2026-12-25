use super::super::{PgConnection, Result};
use crate::invoice_repository::builder::{auth_uid, statement, text, uuid};
use sea_query::{Expr, ExprTrait, Order, Query};

pub(super) async fn inbox(
    db: &mut PgConnection,
    limit: i64,
) -> Result<Vec<(String, String, String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("room_id"), "room_id")
            .column("title")
            .column("display_name")
            .expr_as(text("created_at"), "created_at")
            .from_as(("private", "topics_inbox"), "i")
            .order_by(("i", "created_at"), Order::Desc)
            .order_by(("i", "id"), Order::Asc)
            .limit(limit as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}
pub(super) async fn owner(db: &mut PgConnection, room: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "topics_rooms"))
            .and_where(Expr::col("id").eq(uuid(room)))
            .and_where(Expr::col("kind").eq("topic"))
            .and_where(Expr::col("owner_id").eq(auth_uid())),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(super::super::DENIED)?;
    Ok(())
}
pub(super) async fn sent(
    db: &mut PgConnection,
    room: &str,
    limit: i64,
) -> Result<Vec<(String, String, String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("invitee_id"), "invitee_id")
            .column("display_name")
            .expr_as(text("created_at"), "created_at")
            .from_as(("private", "topics_sent"), "i")
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .order_by(("i", "created_at"), Order::Desc)
            .order_by(("i", "id"), Order::Asc)
            .limit(limit as u64),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn invite_target(db: &mut PgConnection, peer: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "topics_candidates"))
            .and_where(Expr::col("id").eq(uuid(peer)))
            .and_where(Expr::col("staff").eq(true)),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .ok_or(super::super::DENIED)?;
    Ok(())
}

fn at(value: &str) -> Expr {
    Expr::val(value.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
fn null() -> Expr {
    Expr::Constant(Option::<String>::None.into())
}

pub(super) async fn member(db: &mut PgConnection, room: &str, peer: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("user_id")
            .from(("private", "messaging_members"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("user_id").eq(uuid(peer))),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn full(db: &mut PgConnection, room: &str, peer: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "topics_write_invite"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("inviter_id").eq(auth_uid()))
            .and_where(Expr::col("invitee_id").ne(uuid(peer)))
            .and_where(Expr::col("status").eq("pending"))
            .limit(1)
            .offset(59),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn prior(
    db: &mut PgConnection,
    room: &str,
    peer: &str,
) -> Result<Option<(String, bool, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("id"))
            .expr(Expr::col("inviter_id").eq(auth_uid()))
            .column("status")
            .from(("private", "topics_write_invite"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("invitee_id").eq(uuid(peer)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn renew(
    db: &mut PgConnection,
    key: &str,
    fresh: &str,
    when: &str,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "topics_write_invite"))
            .value("id", uuid(fresh))
            .value("inviter_id", crate::invoice_repository::builder::auth_uid())
            .value("status", "pending")
            .value("created_at", at(when))
            .value("decided_at", null())
            .and_where(Expr::col("id").eq(uuid(key)))
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn create(
    db: &mut PgConnection,
    room: &str,
    peer: &str,
    when: &str,
) -> Result<String> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "topics_write_invite"))
            .columns([
                "room_id",
                "inviter_id",
                "invitee_id",
                "status",
                "created_at",
                "decided_at",
            ])
            .values_panic([
                uuid(room),
                crate::invoice_repository::builder::auth_uid(),
                uuid(peer),
                Expr::val("pending"),
                at(when),
                null(),
            ])
            .returning(Query::returning().expr(text("id"))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn revoke_room(db: &mut PgConnection, key: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("room_id"))
            .from(("private", "topics_write_revoke"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn revoke(
    db: &mut PgConnection,
    key: &str,
    room: &str,
    when: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "topics_write_revoke"))
            .value("status", "revoked")
            .value("decided_at", at(when))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("status").eq("pending")),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        != 0)
}

pub(super) async fn revoked(db: &mut PgConnection, key: &str, room: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "topics_write_revoke"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("status").eq("revoked")),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn answer_context(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("room_id"))
            .expr(text("inviter_id"))
            .from(("private", "topics_write_answer"))
            .and_where(Expr::col("id").eq(uuid(key))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn answer_status(
    db: &mut PgConnection,
    key: &str,
    room: &str,
    inviter: &str,
) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .column("status")
            .from(("private", "topics_write_answer"))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("inviter_id").eq(uuid(inviter)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn joined(db: &mut PgConnection, room: &str) -> Result<bool> {
    let (sql, args) = statement(
        Query::select()
            .column("room_id")
            .from(("private", "topics_write_join"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("removed_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn join(db: &mut PgConnection, room: &str, when: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "topics_write_join"))
            .value("joined_at", at(when))
            .value("removed_at", null())
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "topics_write_join"))
                .columns(["room_id", "user_id"])
                .values_panic([uuid(room), crate::invoice_repository::builder::auth_uid()]),
        );
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn answer(
    db: &mut PgConnection,
    key: &str,
    status: &str,
    when: &str,
) -> Result<bool> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "topics_write_answer"))
            .value("status", status.to_owned())
            .value("decided_at", at(when))
            .and_where(Expr::col("id").eq(uuid(key)))
            .and_where(Expr::col("status").eq("pending"))
            .returning_col("id"),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}
