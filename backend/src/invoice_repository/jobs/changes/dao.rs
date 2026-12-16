//! Typed SQL access for visible assignment change pages.
use super::super::*;
use sqlx::postgres::PgRow;

pub(super) async fn visible_page(
    db: &mut PgConnection,
    history: Option<bool>,
    job_id: Option<String>,
    claim_id: Option<String>,
    company_only: bool,
    after_at: Option<String>,
    after_id: Option<String>,
) -> Result<Vec<PgRow>> {
    Ok(sqlx::query("select v.id::text,claim_id::text,status::text,created_at::text,reason,requires_coordination,group_id::text,review,job_id,title,time_zone,run_id,cancel,staff,lecturer_name from private.change_visible v where ($1::boolean is null or (status in ('applied','rejected','withdrawn'))=$1) and ($2::text is null or (job_id=$2 and current_job=$2::text::uuid)) and ($3::text is null or claim_id=$3::text::uuid) and (not $4 or review) and ($5::text is null or v.created_at<$5::text::timestamptz or (v.created_at=$5::text::timestamptz and v.id>$6::text::uuid)) order by v.created_at desc,v.id limit 41")
        .bind(history).bind(job_id).bind(claim_id).bind(company_only).bind(after_at).bind(after_id)
        .fetch_all(&mut *db).await?)
}
