//! Grant policy is read *after* taking the target profile lock. Locking the
//! policy row itself also closes the stale-snapshot race during activation.
//! A missing policy is never interpreted as permission to grant admin.
mod dao;
use super::ReadError;
use sqlx::PgConnection;

pub(super) enum Channel {
    Account,
    Identity,
}

pub(super) async fn administrator(
    db: &mut PgConnection,
    user: &str,
    source: Channel,
) -> Result<(), ReadError> {
    let mode = source.lock_policy(db).await?.ok_or(ReadError::Denied)?;
    match mode.as_str() {
        "disabled" | "enrolment" => Ok(()),
        "required" if source.verified_factor(db, user).await? => Ok(()),
        _ => Err(ReadError::Denied),
    }
}
