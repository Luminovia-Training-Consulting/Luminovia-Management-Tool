//! Ranking policy shared by streamed projections and invoice evidence.
use super::ReadError;
use sqlx::{Row, postgres::PgRow};
mod dao;
pub(super) use dao::{earliest_row, first, latest, newest_id, number, successor};

fn creation_time(value: Option<&str>) -> Result<i128, ReadError> {
    Ok(match value {
        None => i128::MAX,
        Some("infinity") => i128::MAX - 1,
        Some("-infinity") => i128::MIN,
        Some(s) => super::period::stamp(s)?.as_nanosecond(),
    })
}

/// Prefer non-interim items, then the newest invoice, then the lowest UUID.
/// Preserve ASC NULLS LAST for interim and DESC NULLS FIRST for creation.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct InvoiceRank(u8, std::cmp::Reverse<i128>, pub(super) String);
impl InvoiceRank {
    pub(super) fn read(row: &PgRow) -> Result<Self, ReadError> {
        let interim = row
            .try_get::<Option<bool>, _>("interim")?
            .map_or(2, u8::from);
        let created = creation_time(row.try_get("created_at")?)?;
        Ok(Self(
            interim,
            std::cmp::Reverse(created),
            row.try_get("id")?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn null_and_infinite_dates_keep_database_order() {
        let dates = [
            Some("-infinity"),
            Some("2001-01-01 00:00:00+00"),
            Some("infinity"),
            None,
        ];
        let keys = dates.map(|date| creation_time(date).unwrap());
        assert!(keys.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(creation_time(Some("invalid")).is_err());
    }
}
