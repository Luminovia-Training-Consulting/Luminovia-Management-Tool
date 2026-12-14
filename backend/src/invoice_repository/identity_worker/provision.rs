//! Called only after locking the provider identity and authorizing the
//! reservation. No provider metadata contributes roles or profile fields.
use super::*;

#[path = "../../identity_profile_sql.rs"]
mod sql;

#[path = "../../profile_reference.rs"]
mod reference;

pub(super) async fn create(db: &mut PgConnection, user: &str, missing: ReadError) -> Result<()> {
    let allowed = sqlx::query_scalar::<_, bool>(
        "select provision_profiles from private.identity_scope where target=$1::text::uuid
         and actor<>target and op in ('creation','invitation','academy')",
    )
    .bind(user)
    .fetch_optional(&mut *db)
    .await?;
    if allowed != Some(true) {
        return Err(missing);
    }

    // The unique index arbitrates concurrent candidates. Never retry an
    // unrelated constraint failure or a partial write in this transaction.
    for _ in 0..4 {
        let result = sqlx::query_as::<_, (Option<bool>, bool, bool)>(sql::INITIALIZE)
            .bind(user)
            .bind(reference::generate().map_err(|_| ReadError::Unavailable)?)
            .fetch_one(&mut *db)
            .await?;
        match result {
            (Some(true), true, true) => return Ok(()),
            (None, false, false) => continue,
            _ => return Err(CONFLICT),
        }
    }
    Err(CONFLICT)
}
