//! Persistence for personal message reactions and history.
use crate::invoice_repository::builder::{statement, uuid};
use sea_query::{Expr, ExprTrait, Keyword, Query};
use sqlx::PgConnection;

pub(super) async fn reaction_target_exists(
    db: &mut PgConnection,
    message: &str,
) -> Result<bool, sqlx::Error> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "messaging_message_keys"))
            .and_where(Expr::col("id").eq(uuid(message)))
            .and_where(Expr::col("deleted_at").is_null()),
    );
    Ok(sqlx::query_with(sql, args)
        .fetch_optional(db)
        .await?
        .is_some())
}

pub(super) async fn write_reaction(
    db: &mut PgConnection,
    message: &str,
    emoji: &str,
    removed: Option<&str>,
) -> Result<(), sqlx::Error> {
    let updated = crate::invoice_repository::mutation_dao::update_messaging_write_reaction(
        &mut *db, message, emoji, removed,
    )
    .await?;
    if updated.rows_affected() == 0 {
        crate::invoice_repository::insert_dao::messaging_write_reaction(
            db, message, emoji, removed,
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn message_room(
    db: &mut PgConnection,
    message: &str,
) -> Result<Option<String>, sqlx::Error> {
    crate::invoice_repository::projection_dao::messaging_message_keys_for_id(message)
        .scalar_optional(db)
        .await
}

pub(super) async fn lock_hidden_generation(
    db: &mut PgConnection,
    room: &str,
) -> Result<Option<i64>, sqlx::Error> {
    crate::invoice_repository::projection_dao::messaging_write_generation_for_room_id(room)
        .scalar_optional(db)
        .await
}

pub(super) async fn advance_hidden_generation(
    db: &mut PgConnection,
    room: &str,
    previous: i64,
    next: i64,
    clear: bool,
) -> Result<bool, sqlx::Error> {
    let mut query = Query::update();
    if clear {
        query
            .table(("private", "messaging_write_clear"))
            .value("personal_history_cleared", true)
            .value("personal_archived", false)
            .value("pinned", false)
            .value("pinned_rank", Expr::Keyword(Keyword::Null))
            .value("manual_unread_at", Expr::Keyword(Keyword::Null));
    } else {
        query.table(("private", "messaging_write_generation"));
    }
    let (sql, args) = statement(
        query
            .value("hidden_generation", next)
            .and_where(Expr::col("room_id").eq(uuid(room)))
            .and_where(Expr::col("hidden_generation").eq(previous)),
    );
    Ok(sqlx::query_with(sql, args)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
