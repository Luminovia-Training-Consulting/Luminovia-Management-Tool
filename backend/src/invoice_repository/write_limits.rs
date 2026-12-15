//! Write limits for locked, actor-scoped commands. Keep eligibility and
//! replay checks before the probe. Fetch at most one row, even for large
//! histories, without counting or copying the actor's entire collection.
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
        let (query, maximum, seconds): (&str, i64, i64) = match self {
            Self::ForumPost => (
                "select p.created_at::text from private.forum_own_posts p order by p.created_at desc offset $1 limit 1",
                20,
                60,
            ),
            Self::ForumRevision => (
                "select r.created_at::text from private.forum_own_revisions r order by r.created_at desc offset $1 limit 1",
                20,
                60,
            ),
            Self::ForumReport => (
                "select r.created_at::text from private.forum_own_cases r order by r.created_at desc offset $1 limit 1",
                5,
                3600,
            ),
            Self::WikiRevision => (
                "select r.created_at::text from private.wiki_author_revisions r where r.created_at is not null order by r.created_at desc offset $1 limit 1",
                20,
                60,
            ),
            Self::Reservation => (
                "select r.created_at::text from private.reservation_recent r order by r.created_at desc offset $1 limit 1",
                10,
                60,
            ),
        };
        let boundary: Option<String> = sqlx::query_scalar(query)
            .bind(maximum - 1)
            .fetch_optional(db)
            .await?;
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
        const TEMPLATES: i64 = 100;
        let (query,maximum):(_,i64)=match self {
            Self::WorkflowTemplates=>(sqlx::query("select owned from private.workflow_owned_templates offset $1 limit 1"),TEMPLATES),
            Self::PlanTemplates=>(sqlx::query("select owned from private.plan_ops_owned_templates offset $1 limit 1"),TEMPLATES),
            Self::CreatorDrafts=>(sqlx::query("select id from private.creator_edit_drafts where state='editing' offset $1 limit 1"),100),
            Self::Tasks=>(sqlx::query("select id from private.work_edit_tasks where creator_id=auth.uid() offset $1 limit 1"),5000),
            // Deleted posts still occupy a slot in their thread.
            Self::Thread(id)=>(sqlx::query("select 1 from private.forum_entries where thread_id=$1::text::uuid offset $2 limit 1").bind(id),500),
            Self::ActiveTokens(now)=>(sqlx::query("select id from private.api_token_metadata where revoked_at is null and expires_at>$1::text::timestamptz offset $2 limit 1").bind(period::utc(now)),10),
        };
        Ok(query.bind(maximum - 1).fetch_optional(db).await?.is_some())
    }
}
