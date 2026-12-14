//! Called only after locking the provider identity and authorizing the
//! reservation. No provider metadata contributes roles or profile fields.
use super::*;

#[path = "../../identity_profile_sql.rs"]
mod sql;

fn display_reference() -> Result<String> {
    let mut entropy = [0_u8; 10];
    getrandom::fill(&mut entropy).map_err(|_| ReadError::Unavailable)?;

    let mut id = String::with_capacity(27);
    id.push_str("LV");
    for [high, low] in entropy.as_chunks::<2>().0 {
        use std::fmt::Write;
        write!(id, "-{high:02X}{low:02X}").map_err(|_| INVALID)?;
    }
    Ok(id)
}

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
            .bind(display_reference()?)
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
