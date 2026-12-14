//! Side effects are part of the same transaction as the locked source write.
//! The skip marker is active only during that one statement. Subsequent
//! commands retain the target but cannot suppress further message triggers.
use super::ReadError;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;

pub(super) enum Mutation {
    Send,
    Edit(i32),
    Delete(i32),
    Pin,
}
pub(super) fn version(old: i32, changed: bool) -> Result<i32> {
    old.checked_add(i32::from(changed))
        .ok_or(ReadError::Conflict)
}

async fn begin(db: &mut PgConnection, action: &str, target: &str) -> Result<()> {
    sqlx::query(
        "select set_config('luminovia.chat_effect',$1,true),
        set_config('luminovia.chat_effect_target',$2::text::uuid::text,true),
        set_config('luminovia.chat_effect_write','rust-v1',true)",
    )
    .bind(action)
    .bind(target)
    .execute(db)
    .await?;
    Ok(())
}
async fn end(db: &mut PgConnection) -> Result<()> {
    sqlx::query(
        "select set_config('luminovia.chat_effect','',true),
        set_config('luminovia.chat_effect_target','',true),
        set_config('luminovia.chat_effect_write','',true)",
    )
    .execute(db)
    .await?;
    Ok(())
}

impl Mutation {
    pub(super) async fn begin(&self, db: &mut PgConnection, message: &str) -> Result<()> {
        begin(
            db,
            match self {
                Self::Send => "send",
                Self::Edit(_) => "edit",
                Self::Delete(_) => "delete",
                Self::Pin => "pin",
            },
            message,
        )
        .await
    }
    pub(super) async fn finish(self, db: &mut PgConnection) -> Result<()> {
        sqlx::query("select set_config('luminovia.chat_effect_write','',true)")
            .execute(&mut *db)
            .await?;
        let (version, course) = sqlx::query_as::<_, (i32, bool)>(
            "select content_version,course from private.chat_effect_message",
        )
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
        match self {
            Self::Send if version != 1 => return Err(ReadError::Invalid),
            Self::Edit(expected) | Self::Delete(expected) if version != expected => {
                return Err(ReadError::Conflict);
            }
            _ => {}
        }
        if matches!(self, Self::Delete(_)) {
            sqlx::query("delete from private.chat_effect_deleted_entries")
                .execute(&mut *db)
                .await?;
        }
        // A pin-only update preserves the version and can backfill a missing
        // history record, just like any other update of the message.
        sqlx::query(
            "insert into private.chat_effect_history(message_id,version)
            select id,content_version from private.chat_effect_message on conflict do nothing",
        )
        .execute(&mut *db)
        .await?;
        if matches!(self, Self::Delete(_)) {
            sqlx::query("delete from private.chat_effect_deleted_pins")
                .execute(&mut *db)
                .await?;
        }
        if course && !matches!(self, Self::Pin) {
            sqlx::query(
                "insert into private.chat_effect_activity(room_id)
                select room_id from private.chat_effect_message
                on conflict(room_id) do update set revision=excluded.revision",
            )
            .execute(&mut *db)
            .await?;
        }
        end(db).await
    }
}

pub(super) enum Hide<'a> {
    Message(&'a str),
    Room(&'a str),
}
impl Hide<'_> {
    pub(super) async fn apply(self, db: &mut PgConnection) -> Result<bool> {
        let (action, target) = match self {
            Self::Message(id) => ("hide", id),
            Self::Room(id) => ("clear", id),
        };
        begin(db, action, target).await?;
        // Return only a boolean even for a very large room. Existing hidden
        // rows are not retracted again. The view allows only the actor's archive.
        let changed=sqlx::query_scalar::<_,bool>("with inserted as (
          insert into private.messaging_write_hidden(user_id,message_id)
          select auth.uid(),id from private.messaging_message_keys
          where ($1='hide' and id=$2::text::uuid) or ($1='clear' and room_id=$2::text::uuid)
          on conflict do nothing returning message_id
        ), removed as (
          delete from private.chat_effect_hidden_entries e using inserted i where e.message_id=i.message_id
        ) select exists(select from inserted)")
            .bind(action).bind(target).fetch_one(&mut *db).await?;
        end(db).await?;
        Ok(changed)
    }
}
