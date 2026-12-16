//! Persistence for personal message reactions and history.
use sqlx::PgConnection;

pub(super) async fn reaction_target_exists(
    db: &mut PgConnection,
    message: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists(select from private.messaging_message_keys
          where id=$1::text::uuid and deleted_at is null)",
    )
    .bind(message)
    .fetch_one(db)
    .await
}

pub(super) async fn write_reaction(
    db: &mut PgConnection,
    message: &str,
    emoji: &str,
    removed: Option<&str>,
) -> Result<(), sqlx::Error> {
    let updated = sqlx::query(
        "update private.messaging_write_reaction set removed_at=$3::text::timestamptz
        where message_id=$1::text::uuid and emoji=$2",
    )
    .bind(message)
    .bind(emoji)
    .bind(removed)
    .execute(&mut *db)
    .await?;
    if updated.rows_affected() == 0 {
        sqlx::query(
            "insert into private.messaging_write_reaction(message_id,user_id,emoji,removed_at)
            values($1::text::uuid,auth.uid(),$2,$3::text::timestamptz)",
        )
        .bind(message)
        .bind(emoji)
        .bind(removed)
        .execute(db)
        .await?;
    }
    Ok(())
}

pub(super) async fn message_room(
    db: &mut PgConnection,
    message: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "select room_id::text from private.messaging_message_keys where id=$1::text::uuid",
    )
    .bind(message)
    .fetch_optional(db)
    .await
}

pub(super) async fn lock_hidden_generation(
    db: &mut PgConnection,
    room: &str,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "select hidden_generation from private.messaging_write_generation
         where room_id=$1::text::uuid for update",
    )
    .bind(room)
    .fetch_optional(db)
    .await
}

pub(super) async fn advance_hidden_generation(
    db: &mut PgConnection,
    room: &str,
    previous: i64,
    next: i64,
    clear: bool,
) -> Result<bool, sqlx::Error> {
    let query = if clear {
        "update private.messaging_write_clear set personal_history_cleared=true,
             personal_archived=false,pinned=false,pinned_rank=null,manual_unread_at=null,
             hidden_generation=$3 where room_id=$1::text::uuid and hidden_generation=$2"
    } else {
        "update private.messaging_write_generation set hidden_generation=$3
             where room_id=$1::text::uuid and hidden_generation=$2"
    };
    Ok(sqlx::query(query)
        .bind(room)
        .bind(previous)
        .bind(next)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}
