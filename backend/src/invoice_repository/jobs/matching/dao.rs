use super::{PgConnection, Preferences, Result, Value};
use crate::invoice_repository::builder::{statement, text};
use sea_query::Query;

pub(super) type PreferenceRow = (
    i32,
    Vec<String>,
    Vec<String>,
    Vec<i16>,
    Option<String>,
    Option<String>,
    bool,
);
pub(super) type RequirementRow = (
    String,
    i32,
    Option<Vec<String>>,
    Option<Vec<String>>,
    Option<bool>,
);

pub(super) async fn preferences(db: &mut PgConnection) -> Result<Option<PreferenceRow>> {
    let (sql, args) = statement(
        Query::select()
            .columns([
                "version",
                "delivery_formats",
                "teaching_languages",
                "teaching_days",
            ])
            .expr(text("teaching_start"))
            .expr(text("teaching_end"))
            .column("urgent_cover")
            .from(("private", "market_preferences")),
    );
    Ok(sqlx::query_as_with(sql, args).fetch_optional(db).await?)
}

pub(super) async fn lock_preferences(db: &mut PgConnection) -> Result<Option<i32>> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
        .execute(&mut *db)
        .await?;
    let (sql, args) = statement(
        Query::select()
            .column("version")
            .from(("private", "market_write_preferences"))
            .lock_exclusive(),
    );
    Ok(sqlx::query_scalar_with(sql, args)
        .fetch_optional(db)
        .await?)
}

pub(super) async fn write_preferences(
    db: &mut PgConnection,
    exists: bool,
    next: i32,
    p: Preferences,
) -> Result<bool> {
    let statement = if exists {
        "update private.market_write_preferences set version=$1,delivery_formats=$2,teaching_languages=$3,teaching_days=$4,
         teaching_start=$5::text::time,teaching_end=$6::text::time,urgent_cover=$7 where user_id=auth.uid()"
    } else {
        "insert into private.market_write_preferences(user_id,version,delivery_formats,teaching_languages,teaching_days,teaching_start,teaching_end,urgent_cover)
         values(auth.uid(),$1,$2,$3,$4,$5::text::time,$6::text::time,$7)"
    };
    Ok(sqlx::query(statement)
        .bind(next)
        .bind(p.delivery_formats)
        .bind(p.teaching_languages)
        .bind(p.teaching_days)
        .bind(p.teaching_start)
        .bind(p.teaching_end)
        .bind(p.urgent_cover)
        .execute(db)
        .await?
        .rows_affected()
        == 1)
}

pub(super) async fn requirements(
    db: &mut PgConnection,
    key: &str,
) -> Result<Option<RequirementRow>> {
    Ok(sqlx::query_as("select status::text,lifecycle_version,qualification_topics::text[],
         teaching_languages,document_evidence_required from private.market_requirements where id=$1::text::uuid")
        .bind(key).fetch_optional(db).await?)
}

pub(super) async fn lock_job(db: &mut PgConnection, key: &str) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar("select lifecycle_version from private.market_write_jobs where id=$1::text::uuid for update")
        .bind(key).fetch_optional(db).await?)
}

pub(super) async fn count_topics(db: &mut PgConnection, topics: &[String]) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "select count(*) from private.market_topics where id=any($1::text[]::uuid[])",
    )
    .bind(topics)
    .fetch_one(db)
    .await?)
}

pub(super) async fn write_requirements(
    db: &mut PgConnection,
    key: &str,
    topics: &[String],
    languages: &[String],
    evidence: bool,
) -> Result<()> {
    let changed = sqlx::query(
        "update private.market_write_requirements set qualification_topics=$2::text[]::uuid[],
        teaching_languages=$3,document_evidence_required=$4 where job_id=$1::text::uuid",
    )
    .bind(key)
    .bind(topics)
    .bind(languages)
    .bind(evidence)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() == 0 {
        sqlx::query("insert into private.market_write_requirements(job_id,qualification_topics,teaching_languages,document_evidence_required)
           values ($1::text::uuid,$2::text[]::uuid[],$3,$4)")
            .bind(key).bind(topics).bind(languages).bind(evidence).execute(db).await?;
    }
    Ok(())
}

pub(super) async fn save_version(
    db: &mut PgConnection,
    key: &str,
    next: i32,
    version: i32,
    capacity: i32,
) -> Result<Option<i32>> {
    Ok(sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MARKET_WRITE_JOBS,
    )
    .bind(key)
    .bind(next)
    .bind(version)
    .bind(capacity)
    .fetch_optional(db)
    .await?)
}

pub(super) async fn audit(db: &mut PgConnection, key: &str, details: &Value) -> Result<()> {
    sqlx::query(crate::admin_activity::MARKET_WRITE_AUDIT_JOB_MATCHING_REQUIREMENTS_CHANGED)
        .bind(key)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(())
}
