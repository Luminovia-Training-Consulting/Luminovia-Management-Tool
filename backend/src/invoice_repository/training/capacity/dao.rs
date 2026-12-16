//! Stream bounded records on the caller's permission-scoped connection.
//! Borrow text only for the current row. The scheduler retains just its events.
use super::super::super::period::{bounded_rows, stamp};
use super::{PgConnection, ReadError, Timestamp};
use sqlx::Row;

pub(super) struct Window<'a> {
    pub teacher: &'a str,
    pub start: Timestamp,
    pub end: Timestamp,
}

pub(super) struct Share<'a> {
    pub window: Window<'a>,
    pub id: &'a str,
    pub name: &'a str,
    pub kind: &'a str,
}

pub(super) struct CapacityDao<'a>(pub &'a mut PgConnection);

impl CapacityDao<'_> {
    pub async fn shares(
        &mut self,
        begin: Timestamp,
        end: Timestamp,
        mut visit: impl FnMut(Share<'_>),
    ) -> Result<(), ReadError> {
        let query = sqlx::query(READ_SHARES)
            .bind(begin.to_string())
            .bind(end.to_string());
        bounded_rows(self.0, query, |row| {
            let kind = row.try_get("kind")?;
            visit(Share {
                window: Window {
                    teacher: row.try_get("user_id")?,
                    start: stamp(row.try_get("starts_at")?)?,
                    end: stamp(row.try_get("ends_at")?)?,
                },
                id: row.try_get("id")?,
                name: row.try_get("display_name")?,
                kind,
            });
            Ok(())
        })
        .await
    }

    pub async fn bookings(
        &mut self,
        begin: Timestamp,
        end: Timestamp,
        teachers: &[String],
        mut visit: impl FnMut(Window<'_>),
    ) -> Result<(), ReadError> {
        let query = sqlx::query(READ_BOOKED)
            .bind(begin.to_string())
            .bind(end.to_string())
            .bind(teachers);
        bounded_rows(self.0, query, |row| {
            visit(Window {
                teacher: row.try_get("lecturer_id")?,
                start: stamp(row.try_get("starts_at")?)?,
                end: stamp(row.try_get("ends_at")?)?,
            });
            Ok(())
        })
        .await
    }
}

const READ_SHARES:&str="select id::text,user_id::text,display_name,starts_at::text,ends_at::text,kind::text
 from private.training_shares s where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz order by s.starts_at,s.id limit $3";
const READ_BOOKED: &str =
    "select lecturer_id::text,starts_at::text,ends_at::text from private.training_booked
 where starts_at<$2::text::timestamptz and ends_at>$1::text::timestamptz
 and lecturer_id=any($3::text[]::uuid[]) limit $4";
