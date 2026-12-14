//! Each capacity writer already holds its installation lock. Lock the
//! matching seat row next, advance its bigint in Rust and require the same
//! row/version when writing it. A missing scoped row is never initialized.
use super::{CONFLICT, DENIED, PgConnection, Result};

pub(crate) enum SeatWriter {
    Activation,
    Invitation,
    Identity,
}

impl SeatWriter {
    pub(crate) async fn advance(self, db: &mut PgConnection) -> Result<()> {
        let (lock, save) = match self {
            Self::Activation => (
                "select revision from private.academy_activation_seat for update",
                "update private.academy_activation_seat set revision=$2 where revision=$1 returning revision",
            ),
            Self::Invitation => (
                "select revision from private.invite_academy_seat for update",
                "update private.invite_academy_seat set revision=$2 where revision=$1 returning revision",
            ),
            Self::Identity => (
                "select revision from private.identity_semaphore for update",
                "update private.identity_semaphore set revision=$2 where revision=$1 returning revision",
            ),
        };
        advance(db, lock, save).await
    }
}

/// Only the local Academy installer has this table privilege. The HTTP and
/// worker adapters above must use their respective single-row views.
pub async fn advance_installation_seat_revision(
    db: &mut PgConnection,
) -> std::result::Result<(), super::ReadError> {
    advance(
        db,
        "select revision from private.academy_seat_revision where singleton for update",
        "update private.academy_seat_revision set revision=$2 where singleton and revision=$1 returning revision",
    ).await
}

async fn advance(db: &mut PgConnection, lock: &'static str, save: &'static str) -> Result<()> {
    let previous = sqlx::query_scalar::<_, i64>(lock)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let next = previous.checked_add(1).ok_or(CONFLICT)?;
    let stored = sqlx::query_scalar::<_, i64>(save)
        .bind(previous)
        .bind(next)
        .fetch_optional(db)
        .await?;
    if stored != Some(next) {
        return Err(CONFLICT);
    }
    Ok(())
}
