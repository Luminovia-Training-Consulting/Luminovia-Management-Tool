use crate::invoice_repository::builder::{statement, text, uuid};
use sea_query::{Expr, ExprTrait, Query, UpdateStatement};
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
pub(super) async fn owner(db: &mut PgConnection) -> Result<Option<String>> {
    let (s, a) = statement(
        Query::select()
            .expr(text("lecturer_id"))
            .from(("private", "appeal_write_claims"))
            .lock_exclusive(),
    );
    sqlx::query_scalar_with(s, a).fetch_optional(db).await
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
            .expr(Expr::col("reviewed_by").eq(crate::invoice_repository::builder::auth_uid()))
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
            .value(
                "reviewed_by",
                crate::invoice_repository::builder::auth_uid(),
            )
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
