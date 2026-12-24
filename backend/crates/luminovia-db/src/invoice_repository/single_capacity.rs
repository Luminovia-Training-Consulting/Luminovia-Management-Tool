//! New jobs have one position. While legacy jobs still have multiple
//! confirmed lecturers, keep those positions but never introduce a vacancy.
use super::ReadError;
pub(super) use luminovia_domain::single_capacity_sql::Source;
use sqlx::PgConnection;

pub(super) struct Retained(i32);
impl Retained {
    pub(super) fn capacity(&self) -> i32 {
        self.0.max(1)
    }
    pub(super) fn state<'a>(&self, previous: &'a str, requested: &'a str) -> &'a str {
        if self.0 > 0 && requested == "draft" && matches!(previous, "published" | "filled") {
            previous
        } else {
            requested
        }
    }
}

pub(in crate::invoice_repository) trait SourceExt: Copy {
    // The job row is already locked by the owning command. Read the claims
    // after any cancellation or addition inside this same transaction.
    async fn retained(self, db: &mut PgConnection, job: &str) -> Result<Retained, ReadError>;
    async fn capacity(self, db: &mut PgConnection, job: &str) -> Result<i32, ReadError>;
}

impl SourceExt for Source {
    async fn retained(self, db: &mut PgConnection, job: &str) -> Result<Retained, ReadError> {
        let mut rows = super::capacity_dao::occupied(db, self, job);
        let mut count = 0;
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            row?;
            if count == 50_000 {
                return Err(ReadError::TooLarge);
            }
            count += 1;
        }
        Ok(Retained(count))
    }
    async fn capacity(self, db: &mut PgConnection, job: &str) -> Result<i32, ReadError> {
        Ok(self.retained(db, job).await?.capacity())
    }
}
