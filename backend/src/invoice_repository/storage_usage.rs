//! No object names, keys or owner ids cross the database boundary.
//! Use a cursor so allocation holds a single consistent snapshot and memory
//! stays bounded independently of the size of the installation.
use super::ReadError;
use sqlx::PgConnection;
pub(super) enum Scope {
    Academy,
    Reservation { owner: i64, total: i64 },
}
pub(super) async fn bytes(db: &mut PgConnection, scope: Scope) -> Result<i64, ReadError> {
    let statement = match scope {
        Scope::Academy => {
            "declare stored_sizes no scroll cursor for select size_bytes,false from private.academy_stored_sizes"
        }
        Scope::Reservation { .. } => {
            "declare stored_sizes no scroll cursor for select size_bytes,owned from private.reservation_stored_sizes"
        }
    };
    sqlx::query(statement).execute(&mut *db).await?;
    let mut total = 0_i64;
    let mut owner = 0_i64;
    loop {
        let rows: Vec<(i64, bool)> = sqlx::query_as("fetch forward 2048 from stored_sizes")
            .fetch_all(&mut *db)
            .await?;
        let done = rows.len() < 2048;
        for (size, owned) in rows {
            if size < 0 {
                return Err(ReadError::Invalid);
            }
            total = total.checked_add(size).ok_or(ReadError::TooLarge)?;
            if owned {
                owner += size;
            }
        }
        if let Scope::Reservation {
            owner: max_owner,
            total: max_total,
        } = scope
            && (total > max_total || owner > max_owner)
        {
            sqlx::query("close stored_sizes").execute(&mut *db).await?;
            return Err(ReadError::RateLimited);
        }
        if done {
            break;
        }
    }
    sqlx::query("close stored_sizes").execute(db).await?;
    Ok(total)
}
