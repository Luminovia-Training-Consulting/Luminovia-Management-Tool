//! Each caller already holds FOR UPDATE on the course run. A separate
//! READ COMMITTED statement sees the winner when two writers want the last
//! seat. Keep the reservation locked through the enrolment and its effects.
use super::ReadError;
use sqlx::PgConnection;
mod dao;

#[derive(Clone, Copy)]
pub(super) enum Writer {
    Command,
    Integration,
}

impl Writer {
    pub(super) async fn check(self, db: &mut PgConnection, status: &str) -> Result<(), ReadError> {
        let facts = self.facts(db).await?.ok_or(ReadError::Denied)?;
        if facts.edition != "internal" && facts.draft {
            let capacity = published_capacity(facts.published, facts.capacity)?;
            if self.reached(db, capacity).await? {
                return Err(ReadError::AcademyCourseCapacityReached);
            }
        }
        dao::checked(db, &format!("v1/{}/{}/{status}", facts.run, facts.learner)).await?;
        Ok(())
    }
}

fn published_capacity(published: bool, capacity: Option<i32>) -> Result<i32, ReadError> {
    match (published, capacity) {
        (true, Some(value)) if value > 0 => Ok(value),
        (true, Some(_)) => Err(ReadError::AcademyCourseCapacityReached),
        _ => Err(ReadError::AcademyCourseUnpublished),
    }
}

pub(super) async fn finish(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    dao::checked(db, "").await
}
