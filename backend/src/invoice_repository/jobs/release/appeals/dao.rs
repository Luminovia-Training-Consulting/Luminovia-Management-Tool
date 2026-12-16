use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Func, Order, Query, UpdateStatement};
use sqlx::{PgConnection, postgres::PgRow};
type Result<T> = std::result::Result<T, sqlx::Error>;
fn time(at: &str) -> Expr {
    Expr::val(at.to_owned())
        .cast_as("text")
        .cast_as("timestamptz")
}
async fn update(db: &mut PgConnection, q: &UpdateStatement) -> Result<u64> {
    let (s, a) = statement(q);
    Ok(sqlx::query_with(s, a).execute(db).await?.rows_affected())
}
pub(super) async fn settings(db: &mut PgConnection) -> Result<Option<(String, i32, i32)>> {
    let (s, a) = statement(
        Query::select()
            .columns(["mode", "lead_hours", "revision"])
            .from(("private", "appeal_policy")),
    );
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
pub(super) async fn save(
    db: &mut PgConnection,
    mode: &str,
    hours: i32,
    revision: i32,
    next: i32,
) -> Result<u64> {
    update(
        db,
        Query::update()
            .table(("private", "appeal_write_policy"))
            .value("mode", mode.to_owned())
            .value("lead_hours", hours)
            .value("revision", next)
            .and_where(Expr::col("revision").eq(revision)),
    )
    .await
}
pub(super) async fn manager(db: &mut PgConnection) -> Result<Option<bool>> {
    let (s, a) = statement(
        Query::select()
            .column("manager")
            .from(("private", "market_actor")),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn cases(
    db: &mut PgConnection,
    history: bool,
    cursor: Option<(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr(text("id"))
        .expr(text("claim_id"))
        .expr(text("job_id"))
        .columns(["title", "display_name", "status"])
        .expr(text("created_at"))
        .expr(text("resolved_at"))
        .columns(["claim_status", "own", "invoiced", "emergency"])
        .from(("private", "release_items_v2"));
    let field = if history {
        q.and_where(Expr::col("status").ne("pending"));
        "resolved_at"
    } else {
        q.and_where(Expr::col("status").eq("pending"));
        "created_at"
    };
    // With descending time and ascending ID, equal timestamps advance to the next larger ID.
    if let Some((at, key)) = cursor {
        q.and_where(
            Expr::col(field).lt(time(&at)).or(Expr::col(field)
                .eq(time(&at))
                .and(Expr::col("id").gt(uuid(&key)))),
        );
    }
    let (s, a) = statement(
        q.order_by(field, Order::Desc)
            .order_by("id", Order::Asc)
            .limit(201),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn history(
    db: &mut PgConnection,
    pending: bool,
    cursor: Option<(String, String)>,
) -> Result<Vec<PgRow>> {
    let mut q = Query::select();
    q.expr(text("claim_id"))
        .expr(text("job_id"))
        .columns(["title", "display_name", "removal_reason", "reason"])
        .expr(text("created_at"))
        .columns(["decision", "decision_reason"])
        .from(("private", "appeal_history"))
        .and_where(if pending {
            Expr::col("decision").is_null()
        } else {
            Expr::col("decision").is_not_null()
        });
    if let Some((at, key)) = cursor {
        q.and_where(
            Expr::tuple([Expr::col("created_at"), Expr::col("claim_id")])
                .lt(Expr::tuple([time(&at), uuid(&key)])),
        );
    }
    let (s, a) = statement(
        q.order_by("created_at", Order::Desc)
            .order_by("claim_id", Order::Desc)
            .limit(30),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn owner(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .from(("private", "appeal_write_claims"))
            .lock_exclusive(),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
}
pub(super) async fn events(db: &mut PgConnection) -> Result<Vec<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("id"))
            .expr(text("actor_id"))
            .column("reason")
            .from(("private", "appeal_events"))
            .order_by("created_at", Order::Desc)
            .order_by("id", Order::Desc)
            .limit(50001),
    );
    sqlx::query_with(s, a).fetch_all(db).await
}
pub(super) async fn prior(db: &mut PgConnection) -> Result<Option<(String, String)>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("removal_event_id"))
            .column("reason")
            .from(("private", "appeal_write_own")),
    );
    sqlx::query_as_with(s, a).fetch_optional(db).await
}
pub(super) async fn submit(
    db: &mut PgConnection,
    claim: &str,
    event: &str,
    reason: &str,
) -> Result<()> {
    let (s, a) = statement(
        Query::insert()
            .into_table(("private", "appeal_write_own"))
            .columns(["claim_id", "removal_event_id", "reason"])
            .values_panic([uuid(claim), uuid(event), Expr::val(reason)]),
    );
    sqlx::query_with(s, a).execute(db).await?;
    Ok(())
}
pub(super) async fn review(db: &mut PgConnection) -> Result<Option<PgRow>> {
    let (s, a) = statement(
        Query::select()
            .columns(["decision", "decision_reason"])
            .expr(Expr::col("reviewed_by").eq(Func::cust("auth.uid")))
            .from(("private", "appeal_write_review"))
            .lock_exclusive(),
    );
    sqlx::query_with(s, a).fetch_optional(db).await
}
pub(super) async fn decide(
    db: &mut PgConnection,
    decision: bool,
    reason: &str,
    at: &str,
) -> Result<u64> {
    update(
        db,
        Query::update()
            .table(("private", "appeal_write_review"))
            .value("decision", decision)
            .value("decision_reason", reason.to_owned())
            .value("reviewed_at", time(at))
            .value("reviewed_by", Func::cust("auth.uid"))
            .and_where(Expr::col("decision").is_null()),
    )
    .await
}
pub(super) async fn refresh(
    db: &mut PgConnection,
    owner: &str,
    claim: &str,
    at: &str,
) -> Result<u64> {
    update(
        db,
        Query::update()
            .table(("private", "appeal_write_notifications"))
            .value("read_at", Expr::Constant(Option::<String>::None.into()))
            .value("created_at", time(at))
            .and_where(Expr::col("kind").eq("claim_cancelled"))
            .and_where(Expr::col("user_id").eq(uuid(owner)))
            .and_where(Expr::col("resource_id").eq(uuid(claim))),
    )
    .await
}
