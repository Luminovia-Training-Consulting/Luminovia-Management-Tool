use super::super::Result;
use sqlx::{PgConnection, Row};

pub(super) async fn custom(db: &mut PgConnection, key: &str) -> Result<bool> {
    use crate::invoice_repository::builder::statement;
    use sea_query::{Expr, ExprTrait, Query};
    let (sql, args) = statement(
        Query::select()
            .columns([
                "contact_name",
                "contact_email",
                "contact_phone",
                "contact_description",
            ])
            .from(("private", "dispatch_brief"))
            .and_where(
                Expr::col("job_id").eq(Expr::val(key.to_owned()).cast_as("text").cast_as("uuid")),
            ),
    );
    let Some(row) = sqlx::query_with(sql, args).fetch_optional(db).await? else {
        return Ok(false);
    };
    for field in [
        "contact_name",
        "contact_email",
        "contact_phone",
        "contact_description",
    ] {
        if !row.try_get::<&str, _>(field)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) async fn read(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<sqlx::postgres::PgRow>> {
    Ok(sqlx::query("select r.version,r.contact_visibility,b.reference_url,b.reference_label,b.reference_description,b.contact_name,b.contact_email,b.contact_phone,b.contact_description from private.dispatch_references r left join private.dispatch_brief b on b.job_id=r.job_id where r.job_id=$1::text::uuid").bind(key).fetch_optional(db).await?)
}
pub(super) async fn lock_request(db: &mut PgConnection, request: &str) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('job-briefing-request:'||auth.uid()::text||':'||$1,0))").bind(request).execute(db).await?;
    Ok(())
}
pub(super) async fn request(
    db: &mut PgConnection,
    request: &str,
) -> Result<Option<(String, i32, String)>> {
    Ok(sqlx::query_as("select job_id::text,expected_version,request_payload::text from private.dispatch_write_requests where request_id=$1::text::uuid").bind(request).fetch_optional(db).await?)
}
pub(super) async fn status(db: &mut PgConnection, key: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar(
        "select status from private.dispatch_write_jobs where id=$1::text::uuid for update",
    )
    .bind(key)
    .fetch_optional(db)
    .await?)
}
pub(super) async fn version(db: &mut PgConnection, key: &str) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar(
        "select version from private.dispatch_write_brief where job_id=$1::text::uuid for update",
    )
    .bind(key)
    .fetch_optional(db)
    .await?)
}

pub(super) async fn write(
    db: &mut PgConnection,
    key: &str,
    exists: bool,
    fields: [&str; 8],
    saved: i32,
) -> Result<()> {
    let stmt = if exists {
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_DISPATCH_WRITE_BRIEF
    } else {
        crate::invoice_repository::business_activity::CREATED_DISPATCH_WRITE_BRIEF
    };
    let mut query = sqlx::query(stmt).bind(key);
    for field in fields {
        query = query.bind(field);
    }
    query = query.bind(saved);
    if exists {
        query = query.bind(crate::invoice_repository::period::write_time());
    }
    query.execute(&mut *db).await?;
    Ok(())
}

pub(super) async fn record_request(
    db: &mut PgConnection,
    request: &str,
    key: &str,
    expected: i32,
    input: &serde_json::Value,
    saved: i32,
) -> Result<()> {
    sqlx::query("insert into private.dispatch_write_requests(actor_id,request_id,job_id,expected_version,request_payload,saved_version) values(auth.uid(),$1::text::uuid,$2::text::uuid,$3,$4::text::jsonb,$5)")
 .bind(request).bind(key).bind(expected).bind(input.to_string()).bind(saved).execute(&mut *db).await?;
    Ok(())
}
