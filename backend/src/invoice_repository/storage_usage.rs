//! No object names, keys or owner ids cross the database boundary. Stream one
//! statement snapshot so memory stays bounded independently of installation size.
use super::ReadError;
use sqlx::PgConnection;
mod dao;
pub(super) enum Scope {
    Academy,
    Reservation { owner: i64, total: i64 },
}
pub(super) async fn bytes(db: &mut PgConnection, scope: Scope) -> Result<i64, ReadError> {
    if let Scope::Reservation { owner, total } = scope
        && (owner < 0 || total < 0)
    {
        return Err(ReadError::RateLimited);
    }
    let mut total = 0_i64;
    let mut owner = 0_i64;
    let mut rows = dao::sizes(db, &scope);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let (size, owned) = row?;
        if size < 0 {
            return Err(ReadError::Invalid);
        }
        total = total.checked_add(size).ok_or(ReadError::TooLarge)?;
        if owned {
            owner = owner.checked_add(size).ok_or(ReadError::TooLarge)?;
        }
        if let Scope::Reservation {
            owner: max_owner,
            total: max_total,
        } = scope
            && (total > max_total || owner > max_owner)
        {
            return Err(ReadError::RateLimited);
        }
    }
    Ok(total)
}
