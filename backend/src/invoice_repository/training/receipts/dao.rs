//! Bounded, parameterized reads for training receipt history.
use super::super::{LIMIT, ReadError, bounded};
use sqlx::PgConnection;

pub(super) type Receipt = (String, String, String);
pub(super) struct Escalation {
    pub(super) run: String,
    pub(super) issue: String,
    pub(super) fingerprint: String,
    pub(super) id: String,
    pub(super) state: String,
    pub(super) due_at: Option<String>,
    pub(super) assignee: String,
}

pub(super) async fn receipts(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<Receipt>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    bounded(
        sqlx::query_as(
            "select run_id::text,issue,fingerprint from private.training_receipts
         where run_id=any($1::text[]::uuid[]) limit $2",
        )
        .bind(ids)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )
}

pub(super) async fn escalations(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<Escalation>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = bounded(
        sqlx::query_as::<
            _,
            (
                String,
                String,
                String,
                String,
                String,
                Option<String>,
                String,
            ),
        >(
            "select run_id::text,issue,fingerprint,id::text,state::text,due_at::text,display_name
         from private.training_escalations e where run_id=any($1::text[]::uuid[])
         order by e.created_at desc,e.id limit $2",
        )
        .bind(ids)
        .bind(LIMIT)
        .fetch_all(db)
        .await?,
    )?;
    Ok(rows
        .into_iter()
        .map(
            |(run, issue, fingerprint, id, state, due_at, assignee)| Escalation {
                run,
                issue,
                fingerprint,
                id,
                state,
                due_at,
                assignee,
            },
        )
        .collect())
}
