//! Scheduler uses only target-scoped views. The signed status update retains
//! the installer's exact statement fingerprint.
use super::{PgConnection, PgRow};
use luminovia_backend::invoice_repository::builder::{statement, text, uuid};
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockBehavior, LockType, Order, Query, SelectStatement,
};
use sqlx::postgres::PgQueryResult;
type Result<T> = std::result::Result<T, sqlx::Error>;
const NS: &str = "portal_publication";

fn queue(open: bool) -> SelectStatement {
    let mut q = Query::select();
    q.expr(Expr::col(("j", "id")).cast_as("text"));
    if !open {
        q.column(("j", "status"));
    }
    q.from_as((NS, "jobs"), "j")
        .join_as(
            JoinType::InnerJoin,
            (NS, "due_jobs"),
            "p",
            Expr::col(("p", "job_id")).equals(("j", "id")),
        )
        .and_where(Expr::col(("p", "state")).eq(if open { "scheduled" } else { "active" }))
        .order_by(
            (
                "p",
                if open {
                    "opens_at"
                } else {
                    "selection_ends_at"
                },
            ),
            Order::Asc,
        )
        .order_by(("p", "job_id"), Order::Asc)
        .limit(20)
        .lock_with_tables_behavior(LockType::Update, ["j"], LockBehavior::SkipLocked);
    q
}
pub(super) async fn due(db: &mut PgConnection) -> Result<Vec<String>> {
    let (s, v) = statement(&queue(true));
    sqlx::query_scalar_with(s, v).fetch_all(db).await
}
pub(super) async fn ending(db: &mut PgConnection) -> Result<Vec<(String, String)>> {
    let (s, v) = statement(&queue(false));
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) enum Transition {
    Block,
    Open(bool),
    Close(bool),
}
pub(super) async fn advance(db: &mut PgConnection, step: Transition) -> Result<PgQueryResult> {
    let (next, closing) = match step {
        Transition::Block => ("blocked", false),
        Transition::Open(market) => (if market { "released" } else { "active" }, false),
        Transition::Close(priority) => (if priority { "released" } else { "expired" }, true),
    };
    let mut q = Query::update();
    q.table((NS, "plan"))
        .value("state", next)
        .and_where(Expr::col("state").eq(if closing { "active" } else { "scheduled" }));
    if closing {
        q.and_where(Expr::col("selection_ends_at").lte(Func::cust("clock_timestamp")));
    }
    let (s, v) = statement(&q);
    sqlx::query_with(s, v).execute(db).await
}
// The queue locks only the job. Fetch the current reviewer and audience
// from the due plan under its own lock, outside the publication savepoint.
fn lock_plan(open: bool) -> SelectStatement {
    let (state, deadline) = if open {
        ("scheduled", "opens_at")
    } else {
        ("active", "selection_ends_at")
    };
    let mut query = Query::select();
    if open {
        query
            .expr_as(text("reviewed_by"), "reviewer")
            .expr_as(text("worker_request_id"), "request")
            .column("job_version")
            .expr_as(text("selection_ends_at"), "deadline");
    }
    query
        .column("audience")
        .from((NS, "plan"))
        .and_where(Expr::col("state").eq(state))
        .and_where(Expr::col(deadline).lte(Func::cust("clock_timestamp")))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .take()
}
pub(super) async fn plan(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, v) = statement(&lock_plan(true));
    sqlx::query_with(s, v).fetch_optional(db).await
}
pub(super) async fn closing_audience(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, v) = statement(&lock_plan(false));
    sqlx::query_scalar_with(s, v).fetch_optional(db).await
}
pub(super) async fn permitted(db: &mut PgConnection) -> Result<bool> {
    let (s, v) = statement(
        Query::select()
            .column("id")
            .from((NS, "permitted"))
            .limit(1),
    );
    Ok(sqlx::query_with(s, v).fetch_optional(db).await?.is_some())
}
pub(super) async fn company(db: &mut PgConnection) -> Result<bool> {
    let (s, v) = statement(
        Query::select()
            .column("id")
            .from((NS, "company"))
            .lock(LockType::Share),
    );
    Ok(sqlx::query_with(s, v).fetch_optional(db).await?.is_some())
}
pub(super) async fn first(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, v) = statement(
        Query::select()
            .expr(text("starts_at"))
            .from((NS, "slots"))
            .order_by(("slots", "starts_at"), Order::Asc)
            .limit(1),
    );
    sqlx::query_scalar_with(s, v).fetch_optional(db).await
}
pub(in super::super) async fn offer(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, v) = statement(
        Query::select()
            .column(sea_query::Asterisk)
            .from((NS, "offer")),
    );
    sqlx::query_with(s, v).fetch_optional(db).await
}
pub(super) async fn prior(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, v) = statement(
        Query::select().expr(
            Func::cust("current_setting")
                .arg("request.jwt.claims")
                .arg(true),
        ),
    );
    sqlx::query_scalar_with(s, v).fetch_one(db).await
}
pub(super) async fn claims(
    db: &mut PgConnection,
    value: String,
    lock: Option<(&str, &str)>,
) -> Result<()> {
    let mut q = Query::select();
    q.expr(
        Func::cust("set_config")
            .arg("request.jwt.claims")
            .arg(value)
            .arg(true),
    );
    if let Some((actor, request)) = lock {
        q.expr(
            Func::cust("pg_advisory_xact_lock").arg(
                Func::cust("hashtextextended")
                    .arg(format!("job-request:{actor}{request}"))
                    .arg(0i64),
            ),
        );
    }
    let (s, v) = statement(&q);
    sqlx::query_with(s, v).execute(db).await?;
    Ok(())
}
pub(super) async fn materials(db: &mut PgConnection, id: &str) -> Result<()> {
    let (s, v) = statement(
        Query::select().expr(
            Func::cust("set_config")
                .arg("luminovia.publication_materials")
                .arg(id.to_owned())
                .arg(true),
        ),
    );
    sqlx::query_with(s, v).execute(db).await?;
    Ok(())
}
fn payload(value: &str) -> Expr {
    Expr::val(value.to_owned()).cast_as("text").cast_as("jsonb")
}
pub(super) async fn replay(db: &mut PgConnection, value: &str) -> Result<Option<bool>> {
    let (s, v) = statement(
        Query::select()
            .expr(Expr::col("payload").eq(payload(value)))
            .from((NS, "receipts")),
    );
    sqlx::query_scalar_with(s, v).fetch_optional(db).await
}
pub(super) async fn record(
    db: &mut PgConnection,
    actor: &str,
    request: &str,
    value: &str,
    id: &str,
) -> Result<PgQueryResult> {
    let (s, v) = statement(
        Query::insert()
            .into_table((NS, "receipts"))
            .columns(["actor_id", "request_id", "payload", "result"])
            .values_panic([uuid(actor), uuid(request), payload(value), uuid(id)]),
    );
    sqlx::query_with(s, v).execute(db).await
}
pub(super) async fn publish(
    db: &mut PgConnection,
    state: &str,
    version: i32,
    revision: i32,
) -> Result<PgQueryResult> {
    luminovia_backend::invoice_repository::worker_receipts_dao::publish_job(
        db, state, version, revision,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_queues_lock_only_the_job_and_skip_other_workers() {
        for open in [true, false] {
            let (sql, _) = statement(&queue(open));
            assert!(
                sql.0.contains("FOR UPDATE OF \"j\" SKIP LOCKED"),
                "{}",
                sql.0
            );
            assert!(sql.0.contains(if open {
                "opens_at"
            } else {
                "selection_ends_at"
            }));
            assert!(sql.0.contains("LIMIT $"));
            assert!(!sql.0.contains("reviewed_by") && !sql.0.contains("audience"));
            let (locked, _) = statement(&lock_plan(open));
            assert!(locked.0.contains("FOR UPDATE SKIP LOCKED"));
            assert!(locked.0.contains("audience"));
            assert_eq!(locked.0.contains("reviewed_by"), open);
            assert!(locked.0.contains(if open {
                "opens_at"
            } else {
                "selection_ends_at"
            }));
            assert!(locked.0.contains("clock_timestamp()"));
        }
    }
}
