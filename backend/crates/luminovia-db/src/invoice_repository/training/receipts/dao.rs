//! Bounded, parameterized reads for training receipt history.
use super::super::{LIMIT, ReadError, bounded};
use crate::invoice_repository::builder::{statement, text, uuid_set};
use sea_query::{Order, Query};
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
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .column("issue")
            .column("fingerprint")
            .from(("private", "training_receipts"))
            .and_where(uuid_set("run_id", ids))
            .limit(LIMIT as u64),
    );
    bounded(sqlx::query_as_with(sql, args).fetch_all(db).await?)
}

pub(super) async fn escalations(
    db: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<Escalation>, ReadError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let (sql, args) = statement(
        Query::select()
            .expr_as(text("run_id"), "run_id")
            .column("issue")
            .column("fingerprint")
            .expr_as(text("id"), "id")
            .expr_as(text("state"), "state")
            .expr_as(text("due_at"), "due_at")
            .column("display_name")
            .from(("private", "training_escalations"))
            .and_where(uuid_set("run_id", ids))
            .order_by(("training_escalations", "created_at"), Order::Desc)
            .order_by(("training_escalations", "id"), Order::Asc)
            .limit(LIMIT as u64),
    );
    let rows = bounded(
        sqlx::query_as_with::<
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
            _,
        >(sql, args)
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
