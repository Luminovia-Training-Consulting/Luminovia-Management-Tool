//! Snapshot the delivery data under the same course lock as publication.
//! Any authorization, validation or insertion error aborts the parent claim.
use super::{ReadError, authoring, period::bounded};
use sqlx::PgConnection;
#[path = "../assignment_snapshot_sql.rs"]
mod sql;

pub(super) async fn capture(db: &mut PgConnection, claim: &str) -> Result<(), ReadError> {
    sqlx::query("select set_config('luminovia.delivery_claim',$1::text::uuid::text,true)")
        .bind(claim)
        .execute(&mut *db)
        .await?;
    let run = sqlx::query_scalar::<_, Option<String>>(
        "select course_run_id::text from private.assignment_snapshot_claim",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(ReadError::Denied)?;
    if let Some(run) = run {
        authoring::lock_delivery(db, &run).await?;
        let rows = bounded(sqlx::query(sql::CHECK).fetch_all(&mut *db).await?)?;
        authoring::validate_delivery(rows)?;
        sqlx::query(sql::SAVE).execute(&mut *db).await?;
    }
    sqlx::query("select set_config('luminovia.delivery_claim','',true)")
        .execute(db)
        .await?;
    Ok(())
}
