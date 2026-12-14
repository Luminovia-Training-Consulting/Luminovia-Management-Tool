//! Each caller already holds FOR UPDATE on the course run. A separate
//! READ COMMITTED statement sees the winner when two writers want the last
//! seat. Keep the reservation locked through the enrolment and its effects.
use super::ReadError;
use sqlx::{PgConnection, Row};

#[derive(Clone, Copy)]
pub(super) enum Writer {
    Command,
    Integration,
}

impl Writer {
    fn facts(self) -> &'static str {
        match self {
            Self::Command => {
                "select run_id::text,learner_id::text,edition,published,draft,learner_capacity from private.command_course_capacity"
            }
            Self::Integration => {
                "select run_id::text,learner_id::text,edition,published,draft,learner_capacity from private.ciw_course_capacity"
            }
        }
    }

    fn others(self) -> &'static str {
        match self {
            Self::Command => "select occupied from private.command_course_others limit $1",
            Self::Integration => "select occupied from private.ciw_course_others limit $1",
        }
    }

    pub(super) async fn check(self, db: &mut PgConnection, status: &str) -> Result<(), ReadError> {
        let row = sqlx::query(self.facts())
            .fetch_optional(&mut *db)
            .await?
            .ok_or(ReadError::Denied)?;
        if row.try_get::<&str, _>("edition")? != "internal" && row.try_get::<bool, _>("draft")? {
            let capacity =
                published_capacity(row.try_get("published")?, row.try_get("learner_capacity")?)?;
            // A single anonymous row per other enrolled or completed learner.
            // Once the cap is met, further rows cannot affect the decision.
            let occupied = sqlx::query(self.others())
                .bind(i64::from(capacity))
                .fetch_all(&mut *db)
                .await?
                .len();
            if occupied >= capacity as usize {
                return Err(ReadError::AcademyCourseCapacityReached);
            }
        }
        let run: &str = row.try_get("run_id")?;
        let learner: &str = row.try_get("learner_id")?;
        sqlx::query("select set_config('luminovia.capacity_checked',$1,true)")
            .bind(format!("v1/{run}/{learner}/{status}"))
            .execute(db)
            .await?;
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
    sqlx::query("select set_config('luminovia.capacity_checked','',true)")
        .execute(db)
        .await?;
    Ok(())
}
