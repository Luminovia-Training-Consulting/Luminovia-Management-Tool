//! Called only after locking the provider identity and authorizing the
//! reservation. No provider metadata contributes roles or profile fields.
use super::*;

use luminovia_domain::profile_reference as reference;

pub(super) async fn create(db: &mut PgConnection, user: &str, missing: ReadError) -> Result<()> {
    let allowed = dao::allowed(db, user).await?;
    if allowed != Some(true) {
        return Err(missing);
    }

    // The unique index arbitrates concurrent candidates. Never retry an
    // unrelated constraint failure or a partial write in this transaction.
    for _ in 0..4 {
        let reference = reference::generate().map_err(|_| ReadError::Unavailable)?;
        let result = profile_dao::create(db, user, reference).await?;
        match result {
            (Some(true), true, true) => return Ok(()),
            (None, false, false) => continue,
            _ => return Err(CONFLICT),
        }
    }
    Err(CONFLICT)
}
