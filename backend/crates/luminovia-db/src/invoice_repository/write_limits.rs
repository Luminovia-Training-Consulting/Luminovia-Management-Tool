//! Write limits for locked, actor-scoped commands. Keep eligibility and
//! replay checks before the probe. Fetch at most one row, even for large
//! histories, without counting or copying the actor's entire collection.
mod wire_read_dao;

use super::{ReadError, period};
use jiff::Timestamp;
use sqlx::PgConnection;

pub(super) enum Rate {
    ForumPost,
    ForumRevision,
    ForumReport,
    WikiRevision,
    Reservation,
}

impl Rate {
    pub(super) async fn reached(
        self,
        db: &mut PgConnection,
        observed: Option<Timestamp>,
    ) -> Result<bool, ReadError> {
        let seconds = match self {
            Self::ForumReport => 3600,
            _ => 60,
        };
        let boundary = wire_read_dao::boundary(db, self).await?;
        period::reached(
            observed.unwrap_or_else(Timestamp::now),
            boundary.as_deref(),
            seconds,
        )
    }
}

pub(super) enum Capacity<'a> {
    WorkflowTemplates,
    PlanTemplates,
    CreatorDrafts,
    Tasks,
    Thread(&'a str),
    ActiveTokens(Timestamp),
}
impl Capacity<'_> {
    pub(super) async fn full(self, db: &mut PgConnection) -> Result<bool, ReadError> {
        Ok(wire_read_dao::full(db, self).await?)
    }
}
