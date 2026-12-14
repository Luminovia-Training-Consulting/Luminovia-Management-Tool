//! Preferences describe a teacher's availability. They are never additional
//! prerequisites for booking an assignment.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_expected_version: i32,
    p_payload: Preferences,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    delivery_formats: Vec<String>,
    teaching_languages: Vec<String>,
    teaching_days: Vec<i16>,
    teaching_start: Option<String>,
    teaching_end: Option<String>,
    urgent_cover: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository) struct Edit {
    p_job_id: String,
    p_expected_version: i32,
    p_payload: Requirements,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirements {
    qualification_topics: Vec<String>,
    teaching_languages: Vec<String>,
    #[serde(default)]
    document_evidence_required: bool,
}

fn unique<T: Ord>(mut values: Vec<T>) -> Vec<T> {
    values.sort_unstable();
    values.dedup();
    values
}
fn languages(values: Vec<String>) -> Result<Vec<String>> {
    if values.len() > 12
        || values
            .iter()
            .any(|v| !(2..=3).contains(&v.len()) || !v.bytes().all(|b| b.is_ascii_lowercase()))
    {
        return Err(BAD);
    }
    Ok(unique(values))
}
fn clock(v: Option<String>) -> Result<Option<String>> {
    let Some(v) = v.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let [h1, h2, b':', m1, m2] = *v.as_bytes() else {
        return Err(BAD);
    };
    if ![h1, h2, m1, m2].iter().all(u8::is_ascii_digit) || [h1, h2] > *b"23" || m1 > b'5' {
        return Err(BAD);
    }
    Ok(Some(v))
}
async fn load(db: &mut PgConnection) -> Result<Value> {
    let Some(r)=sqlx::query("select version,delivery_formats,teaching_languages,teaching_days,teaching_start::text,teaching_end::text,urgent_cover from private.market_preferences").fetch_optional(db).await? else{
 return Ok(json!({"version":0,"delivery_formats":[],"teaching_languages":[],"teaching_days":[],"teaching_start":null,"teaching_end":null,"urgent_cover":false}))
 };
    Ok(
        json!({"version":r.try_get::<i32,_>("version")?,"delivery_formats":r.try_get::<Vec<String>,_>("delivery_formats")?,
 "teaching_languages":r.try_get::<Vec<String>,_>("teaching_languages")?,"teaching_days":r.try_get::<Vec<i16>,_>("teaching_days")?,
 "teaching_start":r.try_get::<Option<String>,_>("teaching_start")?,"teaching_end":r.try_get::<Option<String>,_>("teaching_end")?,
 "urgent_cover":r.try_get::<bool,_>("urgent_cover")?}),
    )
}
pub(super) async fn preferences(db: &mut PgConnection, _: Empty) -> Result<Value> {
    authorize(db, Scope::Teacher, false).await?;
    load(db).await
}
pub(super) async fn change(db: &mut PgConnection, p: Change) -> Result<Value> {
    authorize(db, Scope::Teacher, true).await?;
    let input = p.p_payload;
    let start = clock(input.teaching_start)?;
    let end = clock(input.teaching_end)?;
    if start.is_some() != end.is_some()
        || start.is_some() && start >= end
        || input.delivery_formats.len() > 3
        || input
            .delivery_formats
            .iter()
            .any(|f| !matches!(f.as_str(), "online" | "onsite" | "hybrid"))
        || input.teaching_days.len() > 7
        || input.teaching_days.iter().any(|d| !(1..=7).contains(d))
    {
        return Err(BAD);
    }
    let languages = languages(input.teaching_languages)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended(auth.uid()::text,0))")
        .execute(&mut *db)
        .await?;
    let prior: Option<i32> =
        sqlx::query_scalar("select version from private.market_write_preferences for update")
            .fetch_optional(&mut *db)
            .await?;
    if prior.unwrap_or_default() != p.p_expected_version {
        return Err(STALE);
    }
    let next = p.p_expected_version.checked_add(1).ok_or(STALE)?;
    let statement = if prior.is_some() {
        "update private.market_write_preferences set version=$1,delivery_formats=$2,teaching_languages=$3,teaching_days=$4,
 teaching_start=$5::text::time,teaching_end=$6::text::time,urgent_cover=$7 where user_id=auth.uid()"
    } else {
        "insert into private.market_write_preferences(user_id,version,delivery_formats,teaching_languages,teaching_days,teaching_start,teaching_end,urgent_cover)
 values(auth.uid(),$1,$2,$3,$4,$5::text::time,$6::text::time,$7)"
    };
    let n = sqlx::query(statement)
        .bind(next)
        .bind(unique(input.delivery_formats))
        .bind(languages)
        .bind(unique(input.teaching_days))
        .bind(start)
        .bind(end)
        .bind(input.urgent_cover)
        .execute(&mut *db)
        .await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    load(db).await
}

async fn job(db: &mut PgConnection, key: &str) -> Result<Value> {
    let r=sqlx::query("select status::text,lifecycle_version,qualification_topics::text[],teaching_languages,document_evidence_required
 from private.market_requirements where id=$1::text::uuid").bind(key).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(
        json!({"version":r.try_get::<i32,_>("lifecycle_version")?,"can_edit":r.try_get::<&str,_>("status")?=="draft",
 "qualification_topics":r.try_get::<Option<Vec<String>>,_>("qualification_topics")?.unwrap_or_default(),
 "teaching_languages":r.try_get::<Option<Vec<String>>,_>("teaching_languages")?.unwrap_or_default(),
 "document_evidence_required":r.try_get::<Option<bool>,_>("document_evidence_required")?.unwrap_or_default()}),
    )
}
pub(super) async fn requirements(db: &mut PgConnection, p: Job) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    job(db, &id(&p.p_job_id)?).await
}
pub(in crate::invoice_repository) async fn edit(db: &mut PgConnection, p: Edit) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let key = id(&p.p_job_id)?;
    let version:i32=sqlx::query_scalar("select lifecycle_version from private.market_write_jobs where id=$1::text::uuid for update").bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if version != p.p_expected_version {
        return Err(STALE);
    }
    let r = p.p_payload;
    if r.qualification_topics.len() > 20
        || r.document_evidence_required && r.qualification_topics.is_empty()
    {
        return Err(BAD);
    }
    let topics = unique(
        r.qualification_topics
            .iter()
            .map(|t| id(t))
            .collect::<Result<Vec<_>>>()?,
    );
    let languages = languages(r.teaching_languages)?;
    if !topics.is_empty() {
        let found: Vec<String> = sqlx::query_scalar(
            "select id::text from private.market_topics where id=any($1::text[]::uuid[])",
        )
        .bind(&topics)
        .fetch_all(&mut *db)
        .await?;
        if found.len() != topics.len() {
            return Err(BAD);
        }
    }
    let changed=sqlx::query("update private.market_write_requirements set qualification_topics=$2::text[]::uuid[],teaching_languages=$3,document_evidence_required=$4 where job_id=$1::text::uuid")
 .bind(&key).bind(&topics).bind(&languages).bind(r.document_evidence_required).execute(&mut *db).await?;
    if changed.rows_affected() == 0 {
        sqlx::query("insert into private.market_write_requirements(job_id,qualification_topics,teaching_languages,document_evidence_required) values ($1::text::uuid,$2::text[]::uuid[],$3,$4)")
 .bind(&key).bind(&topics).bind(&languages).bind(r.document_evidence_required).execute(&mut *db).await?;
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let saved: i32 = sqlx::query_scalar(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_MARKET_WRITE_JOBS,
    )
    .bind(&key)
    .bind(next)
    .bind(version)
    .bind(
        crate::invoice_repository::single_capacity::Source::Match
            .capacity(db, &key)
            .await?,
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(STALE)?;
    if saved != next {
        return Err(STALE);
    }
    let details = json!({"qualification_topics":topics,"teaching_languages":languages,"document_evidence_required":r.document_evidence_required});
    sqlx::query(crate::admin_activity::MARKET_WRITE_AUDIT_JOB_MATCHING_REQUIREMENTS_CHANGED)
        .bind(&key)
        .bind(details.to_string())
        .execute(&mut *db)
        .await?;
    job(db, &key).await
}
