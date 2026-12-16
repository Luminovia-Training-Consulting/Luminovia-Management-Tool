//! Each capacity writer already holds its installation lock. Lock the
//! matching seat row next, advance its bigint in Rust and require the same
//! row/version when writing it. A missing scoped row is never initialized.
use super::{CONFLICT, DENIED, PgConnection, Result};

mod dao;

pub(crate) enum SeatWriter {
    Activation,
    Invitation,
    Identity,
}

impl SeatWriter {
    pub(crate) async fn advance(self, db: &mut PgConnection) -> Result<()> {
        let target = match self {
            Self::Activation => dao::Target::Activation,
            Self::Invitation => dao::Target::Invitation,
            Self::Identity => dao::Target::Identity,
        };
        advance(db, target).await
    }
}

/// Only the local Academy installer has this table privilege. The HTTP and
/// worker adapters above must use their respective single-row views.
pub async fn advance_installation_seat_revision(
    db: &mut PgConnection,
) -> std::result::Result<(), super::ReadError> {
    advance(db, dao::Target::Installation).await
}

async fn advance(db: &mut PgConnection, target: dao::Target) -> Result<()> {
    let previous = target.lock(db).await?.ok_or(DENIED)?;
    let next = previous.checked_add(1).ok_or(CONFLICT)?;
    let stored = target.save(db, previous, next).await?;
    if stored != Some(next) {
        return Err(CONFLICT);
    }
    Ok(())
}
