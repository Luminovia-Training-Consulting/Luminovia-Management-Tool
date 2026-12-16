//! Side effects are part of the same transaction as the locked source write.
//! The skip marker is active only during that one statement. Subsequent
//! commands retain the target but cannot suppress further message triggers.
mod dao;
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
    local_context!(db,
        "chat_effect" => action,
        "chat_effect_target" => @identifier: target,
        "chat_effect_write" => "rust-v1",
    )
    .await?;
    Ok(())
}
async fn end(db: &mut PgConnection) -> Result<()> {
    local_context!(db,
        "chat_effect" => "",
        "chat_effect_target" => "",
        "chat_effect_write" => "",
    )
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
        local_context!(&mut *db, "chat_effect_write" => "").await?;
        let (version, course) = crate::invoice_repository::projection_dao::chat_effect_message()
            .record_optional::<(i32, bool)>(&mut *db)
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
            dao::Purge::Entries.apply(db).await?;
        }
        // A pin-only update preserves the version and can backfill a missing
        // history record, just like any other update of the message.
        dao::history(db).await?;
        if matches!(self, Self::Delete(_)) {
            dao::Purge::Pins.apply(db).await?;
        }
        if course && !matches!(self, Self::Pin) {
            dao::activity(db).await?;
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
        let changed = dao::hide(db, matches!(self, Self::Room(_)), target).await?;
        end(db).await?;
        Ok(changed)
    }
}
