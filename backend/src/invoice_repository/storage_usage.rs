//! No object names, keys or owner ids cross the database boundary. Stream one
//! statement snapshot so memory stays bounded independently of installation size.
use super::ReadError;
use sqlx::{PgConnection, Row};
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
    let statement = match scope {
        Scope::Academy => "select size_bytes,false from private.academy_stored_sizes",
        Scope::Reservation { .. } => {
            "select size_bytes,owned from private.reservation_stored_sizes"
        }
    };
    let mut total = 0_i64;
    let mut owner = 0_i64;
    let mut rows = sqlx::query(statement).fetch(&mut *db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        let row = row?;
        let size: i64 = row.try_get(0)?;
        let owned: bool = row.try_get(1)?;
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
