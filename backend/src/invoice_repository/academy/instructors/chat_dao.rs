//! Persistence boundary for academy instructor chat membership.
use super::{PgConnection, Result};
use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn room(db: &mut PgConnection, kind: &'static str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .from(("private", "academy_staff_room"))
            .and_where(Expr::col("kind").eq(Expr::Constant(kind.into())))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn active_member(db: &mut PgConnection, room: &str) -> Result<Option<bool>> {
    let (sql, args) = statement(
        Query::select()
            .expr(Expr::col("removed_at").is_null())
            .from(("private", "academy_staff_chat_members"))
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn assign_origin(
    db: &mut PgConnection,
    room: &str,
    teacher: &str,
    existing: bool,
) -> Result<()> {
    let mut update = Query::update();
    update
        .table(("private", "academy_staff_chat_origins"))
        .value("assignment", true)
        .and_where(Expr::col("room_id").eq(uuid(room)));
    if !existing {
        update.value("manual", false).value("unknown", false);
    }
    let (sql, args) = statement(&update);
    if sqlx::query_with(sql, args)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 0
    {
        let (sql, args) = statement(
            Query::insert()
                .into_table(("private", "academy_staff_chat_origins"))
                .columns(["room_id", "user_id", "assignment", "unknown"])
                .values_panic([
                    uuid(room),
                    uuid(teacher),
                    Expr::val(true),
                    Expr::val(existing),
                ]),
        );
        sqlx::query_with(sql, args).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn add_member(db: &mut PgConnection, room: &str, teacher: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::insert()
            .into_table(("private", "academy_staff_chat_members"))
            .columns(["room_id", "user_id"])
            .values_panic([uuid(room), uuid(teacher)]),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn restore_member(db: &mut PgConnection, room: &str, at: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_staff_chat_members"))
            .value("removed_at", Expr::null())
            .value(
                "joined_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("removed_at").is_not_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn lock_origin(
    db: &mut PgConnection,
    room: &str,
) -> Result<Option<(bool, bool, bool)>> {
    let (sql, args) = statement(
        Query::select()
            .columns(["manual", "assignment", "unknown"])
            .from(("private", "academy_staff_chat_origins"))
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .lock_exclusive(),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn owner(db: &mut PgConnection, room: &str) -> Result<Option<String>> {
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("owner_id"), "owner_id")
            .from(("private", "academy_staff_room"))
            .and_where(Expr::col("id").eq(uuid(room))),
    );
    Ok(sqlx::query_scalar_with(sql, args).fetch_one(db).await?)
}

pub(super) async fn remove_member(db: &mut PgConnection, room: &str, at: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_staff_chat_members"))
            .value(
                "removed_at",
                Expr::val(at.to_owned())
                    .cast_as("text")
                    .cast_as("timestamptz"),
            )
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("removed_at").is_null()),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn clear_origin(db: &mut PgConnection, room: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::update()
            .table(("private", "academy_staff_chat_origins"))
            .value("assignment", false)
            .and_where(Expr::col("room_id").eq(uuid(room))),
    );
    sqlx::query_with(sql, args).execute(db).await?;
    Ok(())
}

pub(super) async fn audit(db: &mut PgConnection, action: &str, detail: String) -> Result<()> {
    crate::invoice_repository::journal_dao::academy_staff_audit(db, action, &detail).await?;
    Ok(())
}
