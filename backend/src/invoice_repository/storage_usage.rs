//! No object names, keys or owner ids cross the database boundary. Aggregate in
//! one statement snapshot so memory and round-trips stay constant.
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
    let (total, owner, has_negative) = dao::totals(db, &scope).await.map_err(|error| {
        if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("22003") {
            ReadError::TooLarge
        } else {
            ReadError::from(error)
        }
    })?;
    if has_negative || total < 0 || owner < 0 {
        return Err(ReadError::Invalid);
    }
    if let Scope::Reservation {
        owner: max_owner,
        total: max_total,
    } = scope
        && (total > max_total || owner > max_owner)
    {
        return Err(ReadError::RateLimited);
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoice_repository::builder::statement;

    #[test]
    fn aggregate_queries_sum_stored_sizes_in_database() {
        let (academy_sql, _) = statement(&dao::aggregate_query(&Scope::Academy));
        assert!(
            academy_sql
                .0
                .contains(r#""private"."academy_stored_sizes""#)
        );
        assert!(academy_sql.0.contains("COALESCE(SUM("));
        assert!(academy_sql.0.contains("AS bigint"));
        assert!(academy_sql.0.contains("COALESCE(MIN("));

        let (reservation_sql, _) = statement(&dao::aggregate_query(&Scope::Reservation {
            owner: 100,
            total: 1000,
        }));
        assert!(
            reservation_sql
                .0
                .contains(r#""private"."reservation_stored_sizes""#)
        );
        assert!(reservation_sql.0.contains("COALESCE(SUM("));
        assert!(reservation_sql.0.contains("CASE WHEN"));
        assert!(reservation_sql.0.contains("AS bigint"));
        assert!(reservation_sql.0.contains("COALESCE(MIN("));
    }
}
