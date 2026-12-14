//! Grant policy is read *after* taking the target profile lock. Locking the
//! policy row itself also closes the stale-snapshot race during activation.
//! A missing policy is never interpreted as permission to grant admin.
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
    let (policy, factors) = match source {
        Channel::Account => (
            "select mode from private.account_role_policy for share",
            "select 1 from private.account_role_factor where user_id=$1::text::uuid limit 1",
        ),
        Channel::Identity => (
            "select mode from private.identity_role_policy for share",
            "select 1 from private.identity_role_factor where user_id=$1::text::uuid limit 1",
        ),
    };
    let mode = sqlx::query_scalar::<_, String>(policy)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(ReadError::Denied)?;
    match mode.as_str() {
        "disabled" | "enrolment" => Ok(()),
        "required" => sqlx::query(factors)
            .bind(user)
            .fetch_optional(db)
            .await?
            .map(|_| ())
            .ok_or(ReadError::Denied),
        _ => Err(ReadError::Denied),
    }
}
