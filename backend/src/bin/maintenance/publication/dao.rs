//! Transaction-local publication scope. Only the fixed table lock and
//! installer-fingerprinted audit command require native statement text.
use super::{Attempt, Failure, PgConnection, Result, Value, one};
use luminovia_backend::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, JoinType, LockBehavior, LockType, Order, Query};
const NS: &str = "portal_publication";
fn setting(key: &'static str, value: &str) -> Expr {
    Func::cust("set_config")
        .arg(key)
        .arg(value.to_owned())
        .arg(true)
        .into()
}
pub(super) async fn begin(
    db: &mut PgConnection,
    installation: &str,
    kind: &str,
) -> Result<(bool, bool, Option<i64>)> {
    let (s, v) = statement(
        Query::select()
            .expr(setting("luminovia.publication_installation", installation))
            .expr(setting("luminovia.publication_family", kind)),
    );
    sqlx::query_with(s, v).execute(&mut *db).await?;
    luminovia_backend::transaction_dao::Operation::Publication
        .apply(db)
        .await?;
    let slot = Query::select()
        .column("last_slot")
        .from((NS, "cursor"))
        .and_where(Expr::col("family").eq(kind.to_owned()))
        .lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
        .to_owned();
    let (s, v) = statement(
        Query::select()
            .columns(["ready", "internal"])
            .expr(Expr::from(slot))
            .from((NS, "identity")),
    );
    sqlx::query_as_with(s, v).fetch_one(db).await
}
pub(super) async fn finish(db: &mut PgConnection, kind: &str, slot: i64) -> Result<()> {
    let (s, v) = statement(
        Query::update()
            .table((NS, "cursor"))
            .value("last_slot", slot)
            .and_where(Expr::col("family").eq(kind.to_owned())),
    );
    one(sqlx::query_with(s, v).execute(db).await?)
}
pub(super) enum Gate {
    Reviewer,
    Roles,
    Permissions,
    Company,
    Premium,
    Platform,
    Licence,
}
pub(super) async fn require(db: &mut PgConnection, gate: Gate) -> Attempt<()> {
    let (view, column) = match gate {
        Gate::Reviewer => ("reviewer", "id"),
        Gate::Roles => ("roles", "role"),
        Gate::Permissions => ("permissions", "role"),
        Gate::Platform => ("platform", "singleton"),
        Gate::Company => ("company", "id"),
        Gate::Premium => ("premium", "organisation_id"),
        Gate::Licence => ("licence", "installation_id"),
    };
    let mut q = Query::select();
    q.column(column).from((NS, view));
    if matches!(gate, Gate::Roles | Gate::Permissions) {
        q.order_by(column, Order::Asc);
    }
    if !matches!(gate, Gate::Licence) {
        q.lock(LockType::Share);
    }
    let (s, v) = statement(&q);
    if sqlx::query_with(s, v).fetch_all(db).await?.is_empty() {
        return Err(Failure::Blocked("42501"));
    }
    Ok(())
}
pub(super) async fn target(
    db: &mut PgConnection,
    id: &str,
    published: i32,
    draft: i32,
    stage: &str,
) -> Result<()> {
    let (s, v) = statement(
        Query::select()
            .expr(setting("luminovia.publication_target", id))
            .expr(setting(
                "luminovia.publication_published",
                &published.to_string(),
            ))
            .expr(setting("luminovia.publication_draft", &draft.to_string()))
            .expr(setting("luminovia.publication_stage", stage)),
    );
    sqlx::query_with(s, v).execute(db).await?;
    Ok(())
}
pub(super) async fn candidates(
    db: &mut PgConnection,
    internal: bool,
) -> Result<Vec<(String, i32, i32)>> {
    if !internal {
        let (s, v) = statement(
            Query::select()
                .column("installation_id")
                .from((NS, "pin"))
                .lock(LockType::Share),
        );
        sqlx::query_with(s, v).fetch_one(&mut *db).await?;
    }
    let (s, v) = statement(
        Query::select()
            .expr(Expr::col(("r", "id")).cast_as("text"))
            .column(("d", "published_version"))
            .column(("d", "draft_version"))
            .from_as((NS, "runs"), "r")
            .join_as(
                JoinType::InnerJoin,
                (NS, "due_reviews"),
                "d",
                Expr::col(("d", "run_id")).equals(("r", "id")),
            )
            .order_by(("d", "publish_at"), Order::Asc)
            .order_by(("d", "run_id"), Order::Asc)
            .limit(20)
            .lock_with_tables_behavior(LockType::NoKeyUpdate, ["r"], LockBehavior::SkipLocked),
    );
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn reviewer(db: &mut PgConnection) -> Result<Option<Option<String>>> {
    let (s, v) = statement(
        Query::select()
            .expr(text("scheduler_id"))
            .from((NS, "review"))
            .and_where(Expr::col("state").eq("scheduled"))
            .and_where(Expr::col("publish_at").lte(Func::cust("clock_timestamp")))
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(s, v).fetch_optional(db).await
}
pub(super) async fn reviewed(db: &mut PgConnection, state: &'static str) -> Result<()> {
    let (s, v) = statement(
        Query::update()
            .table((NS, "review"))
            .value("state", state)
            .and_where(Expr::col("state").eq("scheduled")),
    );
    one(sqlx::query_with(s, v).execute(db).await?)
}
pub(super) async fn draft(db: &mut PgConnection) -> Attempt<String> {
    let (s, v) = statement(
        Query::select()
            .expr(text("content"))
            .from((NS, "draft"))
            .lock(LockType::Update),
    );
    sqlx::query_scalar_with(s, v)
        .fetch_optional(db)
        .await?
        .ok_or(Failure::Blocked("42501"))
}
pub(super) async fn promote(db: &mut PgConnection, next: i32, actor: &str) -> Result<()> {
    // Copy the locked JSONB directly, retaining numeric precision.
    let source = Query::select()
        .column("course_run_id")
        .expr(next)
        .column("content")
        .expr(uuid(actor))
        .from((NS, "draft"))
        .to_owned();
    let (s, v) = statement(
        Query::insert()
            .into_table((NS, "revisions"))
            .columns(["course_run_id", "version", "content", "published_by"])
            .select_from(source)
            .expect("four revision fields"),
    );
    one(sqlx::query_with(s, v).execute(&mut *db).await?)?;
    let (s, v) = statement(Query::delete().from_table((NS, "draft")));
    one(sqlx::query_with(s, v).execute(&mut *db).await?)?;
    let (s, v) = statement(
        Query::update()
            .table((NS, "enrolments"))
            .value("course_content_version", next)
            .and_where(Expr::col("course_content_version").is_null()),
    );
    sqlx::query_with(s, v).execute(db).await?;
    Ok(())
}
pub(super) async fn audit(
    db: &mut PgConnection,
    actor: Option<&str>,
    action: &str,
    id: &str,
    details: Value,
) -> Result<()> {
    one(
        luminovia_backend::invoice_repository::worker_receipts_dao::record_publication(
            db,
            actor,
            action,
            id,
            details.to_string(),
        )
        .await?,
    )
}

use luminovia_backend::invoice_repository::builder::uuid_set;
use sea_query::OnConflict;
use sqlx::postgres::PgRow;
pub(super) async fn statuses(
    db: &mut PgConnection,
    mut receive: impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let (s, v) = statement(
        Query::select()
            .column("status")
            .from((NS, "claims"))
            .limit(50001),
    );
    let mut rows = sqlx::query_scalar_with::<_, String, _>(s, v).fetch(db);
    while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
        receive(&row?)?;
    }
    Ok(())
}
pub(super) async fn slots(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (s, v) = statement(
        Query::select()
            .expr_as(text("id"), "id")
            .expr_as(text("starts_at"), "starts_at")
            .expr_as(text("ends_at"), "ends_at")
            .columns(["mode", "overrides_enabled", "override_mode"])
            .from((NS, "slots"))
            .limit(50001),
    );
    sqlx::query_with(s, v).fetch_all(db).await
}
pub(super) async fn topics(
    db: &mut PgConnection,
) -> Result<Vec<(String, Option<String>, bool, bool)>> {
    let (s, v) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("parent_id"))
            .columns(["active", "required"])
            .from((NS, "topics"))
            .limit(50001),
    );
    sqlx::query_as_with(s, v).fetch_all(db).await
}
pub(super) async fn people(db: &mut PgConnection, cursor: Option<&str>) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr_as(text("id"), "id")
        .columns(["senior", "mode"])
        .expr_as(text("percent"), "percent")
        .expr_as(text("daily_rate"), "daily_rate")
        .columns([
            "currency",
            "exempt",
            "cv",
            "languages",
            "required",
            "qualifications",
            "evidence",
            "teaching_language",
        ])
        .from((NS, "candidates"));
    if let Some(after) = cursor {
        q.and_where(Expr::col("id").gt(uuid(after)));
    }
    q.order_by(("candidates", "id"), Order::Asc).limit(100);
    let (s, v) = statement(&q);
    sqlx::query_with(s, v).fetch_all(db).await
}
pub(super) async fn contracts(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    for key in ["user_id", "id", "parent_contract_id"] {
        q.expr_as(text(key), key);
    }
    q.expr_as(Expr::col("version"), "contract_version");
    for key in ["status", "effective_from", "expires_at"] {
        q.expr_as(text(key), key);
    }
    q.column("revoked")
        .from((NS, "contract_facts"))
        .and_where(uuid_set("user_id", ids))
        .limit(50001);
    let (s, v) = statement(&q);
    sqlx::query_with(s, v).fetch_all(db).await
}
pub(super) async fn credentials(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<PgRow>> {
    let (s, v) = statement(
        Query::select()
            .expr_as(text("user_id"), "user_id")
            .expr_as(text("topic_id"), "topic_id")
            .column("verified")
            .expr_as(text("valid_until"), "valid_until")
            .column("evidence")
            .from((NS, "credentials"))
            .and_where(uuid_set("user_id", ids))
            .limit(50001),
    );
    sqlx::query_with(s, v).fetch_all(db).await
}
pub(super) async fn notify(db: &mut PgConnection, job: &str, ids: Vec<&str>) -> Result<()> {
    let mut q = Query::insert();
    q.into_table((NS, "notices"))
        .columns(["user_id", "kind", "resource_id"]);
    for id in ids {
        q.values_panic([uuid(id), Expr::val("job_matching"), uuid(job)]);
    }
    q.on_conflict(OnConflict::new().do_nothing().to_owned());
    let (s, v) = statement(&q);
    sqlx::query_with(s, v).execute(db).await?;
    Ok(())
}
