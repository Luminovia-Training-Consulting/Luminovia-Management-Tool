//! Persistence operations for leaving a waitlist.
use super::super::{DENIED, Result};
use crate::invoice_repository::builder::statement;
use sea_query::Query;
use sqlx::PgConnection;

pub(super) async fn leave(db: &mut PgConnection, job_id: &str) -> Result<()> {
    let (sql, args) = statement(
        Query::select()
            .column("id")
            .from(("private", "waiting_actor"))
            .lock_shared(),
    );
    sqlx::query_with(sql, args)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "delete from private.waiting_interests where job_id=$1::text::uuid and user_id=auth.uid()",
    )
    .bind(job_id)
    .execute(&mut *db)
    .await?;
    sqlx::query("delete from private.waiting_notices where resource_id=$1::text::uuid and user_id=auth.uid()")
        .bind(job_id).execute(db).await?;
    Ok(())
}

pub(super) async fn load_rows(
    db: &mut PgConnection,
    key: Option<&str>,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    Ok(sqlx::query("select job_id::text,joined_at::text,title,status,visible,teaching_language,languages,required,qualifications,evidence,exempt from private.waiting_own w where $1::text is null or job_id=$1::text::uuid order by w.joined_at desc,w.job_id limit 100")
        .bind(key).fetch_all(db).await?)
}
pub(super) async fn subjects(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as("select job_id::text,topic_id::text from private.waiting_subjects where job_id=any($1::text[]::uuid[]) limit 50001").bind(ids).fetch_all(db).await?)
}
pub(super) async fn times(db: &mut PgConnection, ids: &[&str]) -> Result<Vec<(String, String)>> {
    Ok(sqlx::query_as("select job_id::text,ends_at::text from private.waiting_times where job_id=any($1::text[]::uuid[]) limit 50001").bind(ids).fetch_all(db).await?)
}
pub(super) async fn substitution_rows(
    db: &mut PgConnection,
    job: Option<&str>,
) -> Result<Vec<sqlx::postgres::PgRow>> {
    Ok(sqlx::query("select h.id::text,h.job_id::text,h.original_claim_id::text,h.target_user_id::text,h.target_name,h.proposer_name,h.recipient,h.proposer,h.original,h.manager,h.priced,h.reason,h.status,h.expires_at::text,h.created_at::text,h.accepted_claim_id::text,h.released,q.quote::text,q.quote_hash,t.terms::text from private.handoff_history h left join private.handoff_quotes q using(id) left join private.handoff_terms t using(id) where ($1::text is null and h.recipient) or h.job_id=$1::text::uuid order by h.created_at desc,h.id limit 100").bind(job).fetch_all(db).await?)
}
pub(super) async fn authorized_job(db: &mut PgConnection, job: &str) -> Result<bool> {
    Ok(sqlx::query_scalar("select manager or exists(select from private.release_claims_v2 c where c.job_id=$1::text::uuid and c.own) from private.market_actor").bind(job).fetch_optional(db).await?.ok_or(DENIED)?)
}
