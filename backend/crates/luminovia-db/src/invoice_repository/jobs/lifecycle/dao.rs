//! Transition reads stay on the transaction that locked the job.
use super::{PgConnection, Result, Timestamp};
use crate::invoice_repository::{
    builder::{statement, text, uuid},
    period,
};
use sea_query::{Expr, ExprTrait, Query};

pub(super) async fn first_slot(db: &mut PgConnection, key: &str) -> Result<Option<Timestamp>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("starts_at"))
            .from(("private", "lifecycle_slots"))
            .and_where(Expr::col("job_id").eq(uuid(key))),
    );
    period::first_session_start(db, sqlx::query_with(sql, args)).await
}

pub(super) struct Claim {
    pub(super) status: String,
    pub(super) lecturer: Option<String>,
    pub(super) emergency: bool,
}

pub(super) async fn claims(db: &mut PgConnection, key: &str) -> Result<Vec<Claim>> {
    let emergency = Query::select()
        .column("source_claim_id")
        .from(("private", "lifecycle_emergency"))
        .and_where(Expr::col("source_claim_id").equals(("c", "id")))
        .take();
    let (sql, args) = statement(
        Query::select()
            .column("status")
            .expr(text("lecturer_id"))
            .expr(Expr::exists(emergency))
            .from_as(("private", "lifecycle_claims"), "c")
            .and_where(Expr::col(("c", "job_id")).eq(uuid(key)))
            .limit(crate::invoice_repository::MAX_PAYMENTS as u64 + 1),
    );
    let rows = sqlx::query_as_with::<_, (String, Option<String>, bool), _>(sql, args)
        .fetch_all(db)
        .await?;
    Ok(period::bounded(rows)?
        .into_iter()
        .map(|(status, lecturer, emergency)| Claim {
            status,
            lecturer,
            emergency,
        })
        .collect())
}

pub(super) async fn receipt(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(String, String)>> {
    let (sql, args) = statement(
        Query::select()
            .expr(text("payload"))
            .expr(text("result"))
            .from(("private", "market_write_actions"))
            .and_where(Expr::col("actor_id").eq(crate::invoice_repository::builder::auth_uid()))
            .and_where(Expr::col("request_id").eq(uuid(request))),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}
