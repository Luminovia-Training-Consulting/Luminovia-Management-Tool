//! One transactional acceptance path for claim, staff allocation and audited
//! exceptions. Lock order is profile, teacher, job. Never trust a browser fee.
use super::{
    super::{
        contracts::coverage,
        exchange::publication::Dates,
        period::{bounded, stamp},
        pricing::quote::Offer,
    },
    *,
};
use jiff::Timestamp;
use sqlx::{Connection, postgres::PgRow};
mod save;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Claim {
    p_job_id: String,
    p_idempotency_key: String,
    p_terms_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manual {
    p_job_id: String,
    p_lecturer_id: String,
    p_terms_version: i32,
    p_expected_job_version: i32,
    p_request_id: String,
}

struct Command {
    key: String,
    person: String,
    request: String,
    terms: i32,
    review: Option<i32>,
    override_missing: bool,
    replacement: bool,
}

fn status(s: &str) -> Value {
    json!({"status":s})
}
pub(super) async fn claim(db: &mut PgConnection, p: Claim) -> Result<Value> {
    let who:Option<String>=sqlx::query_scalar("select id::text from private.market_actor where teacher or (manager and exists(select from private.reader_roles where role='admin'))").fetch_optional(&mut *db).await?;
    let Some(person) = who else {
        return Ok(status("not_eligible"));
    };
    Command {
        key: id(&p.p_job_id)?,
        person,
        request: id(&p.p_idempotency_key)?,
        terms: p.p_terms_version,
        review: None,
        override_missing: false,
        replacement: false,
    }
    .execute(db)
    .await
}
pub(super) async fn manual(db: &mut PgConnection, p: Manual) -> Result<Value> {
    staff(db, p, false).await
}
pub(super) async fn exception(db: &mut PgConnection, p: Manual) -> Result<Value> {
    staff(db, p, true).await
}
async fn staff(db: &mut PgConnection, p: Manual, override_missing: bool) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    Command {
        key: id(&p.p_job_id)?,
        person: id(&p.p_lecturer_id)?,
        request: id(&p.p_request_id)?,
        terms: p.p_terms_version,
        review: Some(p.p_expected_job_version),
        override_missing,
        replacement: false,
    }
    .execute(db)
    .await
}

fn flag(r: &PgRow, key: &str) -> Result<bool> {
    Ok(r.try_get::<Option<bool>, _>(key)?.unwrap_or(false))
}
fn text<'a>(r: &'a PgRow, key: &str) -> Result<&'a str> {
    Ok(r.try_get(key)?)
}
fn instant_field(r: &PgRow, key: &str) -> Result<Option<Timestamp>> {
    r.try_get::<Option<&str>, _>(key)?.map(stamp).transpose()
}
fn restricted(job: &PgRow, person: &PgRow, now: Timestamp) -> Result<bool> {
    if flag(job, "blocked")? || flag(job, "rejected")? || flag(job, "source")? {
        return Ok(true);
    }
    if job.try_get::<Option<&str>, _>("course_run_id")?.is_some()
        && (flag(job, "company_internal")? || flag(job, "own_lecturers_only")?)
        && (!flag(person, "teacher")? || !flag(job, "member")?)
    {
        return Ok(true);
    }
    if text(job, "status")? == "published"
        && matches!(
            job.try_get::<Option<&str>, _>("audience_state")?,
            Some("active" | "expired")
        )
    {
        let active = instant_field(job, "selection_ends_at")?.is_some_and(|t| t > now);
        let mode = job.try_get::<Option<&str>, _>("audience")?;
        if (mode == Some("selected") || mode == Some("priority") && active)
            && (!active || !flag(job, "invited")?)
        {
            return Ok(true);
        }
    }
    Ok(false)
}
async fn conflict(db: &mut PgConnection, dates: &Dates) -> Result<bool> {
    let first = Timestamp::from_microsecond(dates.first).map_err(|_| INVALID)?;
    let last = Timestamp::from_microsecond(dates.last).map_err(|_| INVALID)?;
    let rows = bounded(
        sqlx::query_as::<_, (String, String)>(
            "select starts_at::text,ends_at::text from private.allocation_busy
 where starts_at<$1::text::timestamptz and ends_at>$2::text::timestamptz limit 50001",
        )
        .bind(last.to_string())
        .bind(first.to_string())
        .fetch_all(db)
        .await?,
    )?;
    for (start, end) in rows {
        if dates.overlaps(
            stamp(&start)?.as_microsecond(),
            stamp(&end)?.as_microsecond(),
        ) {
            return Ok(true);
        }
    }
    Ok(false)
}
impl Command {
    async fn execute(&self, db: &mut PgConnection) -> Result<Value> {
        sqlx::query("select set_config('luminovia.offer_id',$1,true),set_config('luminovia.teacher_id',$2,true)").bind(&self.key).bind(&self.person).execute(&mut *db).await?;
        if sqlx::query("select id from private.allocate_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(status("not_eligible"));
        }
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
            .bind(&self.person)
            .execute(&mut *db)
            .await?;
        let person=sqlx::query("select senior,teacher,admin,mode,percent::text,daily_rate::text,currency,compensation_version,exempt,cv from private.allocation_person")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
        let admin = self.review.is_none() && flag(&person, "admin")?;
        if !admin && !flag(&person, "teacher")? {
            return Ok(status("not_eligible"));
        }
        if let Some((claim,job,state,exception))=sqlx::query_as::<_,(String,String,String,bool)>("select id::text,job_id::text,status,overridden from private.allocation_history where idempotency_key=$1::text::uuid")
 .bind(&self.request).fetch_optional(&mut *db).await?{
 if job!=self.key||self.review.is_some()&&exception!=self.override_missing{return Ok(status("idempotency_conflict"))}
 return Ok(json!({"claim_id":claim,"status":state}))
 }
        if sqlx::query("select id from private.allocate_jobs for update")
            .fetch_optional(&mut *db)
            .await?
            .is_none()
        {
            return Ok(status("unavailable"));
        }
        let job=sqlx::query("select status,course_run_id::text,claim_deadline::text,lifecycle_version,company_internal,capacity::int,time_zone,rate_unit,delivery_type,
 amount::text,total_amount::text,currency,terms,terms_version,archived_at is not null as archived,own_lecturers_only,customer::text,gross_currency,
 pricing_mode,gross_amount::text,gross_total_amount::text,regular_percent::text,senior_percent::text,platform_percent_override::text,
 platform_share_fixed_total::text,platform_share_per_teaching_day::text,training_components::text,training_creation_preset::text,
 audience_state,audience,selection_ends_at::text,invited,member,source,rejected,exists(select from private.allocation_restrictions) as blocked
 from private.allocation_terms").fetch_one(&mut *db).await?;
        let now = Timestamp::now();
        let state = text(&job, "status")?;
        let draft = state == "draft"
            && self.review.is_some()
            && job.try_get::<Option<&str>, _>("course_run_id")?.is_some();
        let market = self.replacement && self.review.is_none();
        if state == "filled" && self.review.is_none() && !market {
            return Ok(status("filled"));
        }
        let deadline = if self.replacement {
            None
        } else {
            instant_field(&job, "claim_deadline")?
        };
        if !draft && state != "published" && !(market && matches!(state, "draft" | "filled"))
            || flag(&job, "archived")?
            || deadline.is_some_and(|t| t <= now)
        {
            return Ok(status("unavailable"));
        }
        if restricted(&job, &person, now)? {
            return Ok(status("not_eligible"));
        }
        let version: i32 = job.try_get("lifecycle_version")?;
        if self.review.is_some_and(|v| v != version)
            || candidates::terms(&job, &person)? != self.terms
        {
            return Ok(status("terms_changed"));
        }
        let existing: Vec<bool> = bounded(
            sqlx::query_scalar("select own from private.allocation_position limit 50001")
                .fetch_all(&mut *db)
                .await?,
        )?;
        let capacity = job.try_get::<i32, _>("capacity")? as usize;
        if existing.len() >= capacity {
            return Ok(status("filled"));
        }
        if existing.contains(&true) {
            return Ok(status("already_assigned"));
        }
        let slots=bounded(sqlx::query("select id::text,starts_at::text,ends_at::text,mode,overrides_enabled,override_mode from private.allocation_slots order by starts_at,id limit 50001").fetch_all(&mut *db).await?)?;
        let Some(dates) = Dates::new(&slots)?.filter(|d| d.first > now.as_microsecond()) else {
            return Ok(status("unavailable"));
        };
        let contract = if admin {
            None
        } else {
            let versions=bounded(sqlx::query("select id::text,parent_contract_id::text,status,effective_from::text,expires_at::text,revoked_at is not null as revoked
 from private.allocation_contracts order by version desc limit 50001").fetch_all(&mut *db).await?)?;
            let contract = coverage(&versions, dates.first, dates.last)?;
            if !self.override_missing
                && !flag(&person, "exempt")?
                && (contract.is_none() || !flag(&person, "cv")?)
            {
                return Ok(status("prerequisite_missing"));
            }
            contract
        };
        if conflict(db, &dates).await? {
            return Ok(status("conflict"));
        }
        let offer = Offer::new(&job, &slots)?;
        let Some((net, components)) = offer.resolved(&person)? else {
            return Ok(status("quote_unavailable"));
        };
        let next = if draft || (market && state == "draft") {
            "draft"
        } else if existing.len() + 1 >= capacity {
            "filled"
        } else {
            "published"
        };
        let now = Timestamp::now();
        if dates.first <= now.as_microsecond()
            || deadline.is_some_and(|t| t <= now)
            || restricted(&job, &person, now)?
        {
            return Ok(status("unavailable"));
        }
        let mut tx = db.begin().await?;
        let claim = self.insert(&mut tx, &job, net, contract.as_deref()).await?;
        let inserted = sqlx::query(
            "insert into private.allocate_slots(claim_id,lecturer_id,starts_at,ends_at)
 select $1::text::uuid,$2::text::uuid,starts_at,ends_at from private.allocation_slots",
        )
        .bind(&claim)
        .bind(&self.person)
        .execute(&mut *tx)
        .await;
        match inserted {
            Err(e) if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("23P01") => {
                tx.rollback().await?;
                return Ok(status("conflict"));
            }
            result => {
                if result?.rows_affected() != slots.len() as u64 {
                    return Err(STALE);
                }
            }
        }
        self.record(&mut tx, &claim, &job, net, components).await?;
        self.confirm(&mut tx, &claim, next, version).await?;
        tx.commit().await?;
        Ok(json!({"status":"confirmed","claim_id":claim}))
    }
}

pub(super) async fn replace(
    db: &mut PgConnection,
    key: &str,
    person: &str,
    request: &str,
    terms: i32,
    version: i32,
) -> Result<Value> {
    Command {
        key: key.into(),
        person: person.into(),
        request: request.into(),
        terms,
        review: Some(version),
        override_missing: false,
        replacement: true,
    }
    .execute(db)
    .await
}

pub(super) async fn transfer(
    db: &mut PgConnection,
    job: &PgRow,
    request: String,
    teacher: String,
    quote: &super::transfer::Quote,
) -> Result<String> {
    let cmd = Command {
        key: text(job, "job_id")?.into(),
        person: teacher,
        request,
        terms: job.try_get("terms_version")?,
        review: None,
        override_missing: false,
        replacement: true,
    };
    let claim = cmd
        .insert(db, job, quote.net, quote.contract.as_deref())
        .await?;
    let n = sqlx::query(
        "insert into private.allocate_slots(claim_id,lecturer_id,starts_at,ends_at)
 select $1::text::uuid,$2::text::uuid,starts_at,ends_at from private.handoff_dates",
    )
    .bind(&claim)
    .bind(&cmd.person)
    .execute(&mut *db)
    .await?
    .rows_affected();
    if n == 0 || Some(n as usize) != quote.terms["sessions"].as_array().map(Vec::len) {
        return Err(STALE);
    }
    cmd.record(db, &claim, job, quote.net, quote.detail.clone())
        .await?;
    cmd.confirm(
        db,
        &claim,
        text(job, "job_status")?,
        job.try_get("lifecycle_version")?,
    )
    .await?;
    Ok(claim)
}

pub(super) async fn marketplace(
    db: &mut PgConnection,
    key: String,
    person: String,
    request: String,
    terms: i32,
) -> Result<Value> {
    Command {
        key,
        person,
        request,
        terms,
        review: None,
        override_missing: false,
        replacement: true,
    }
    .execute(db)
    .await
}
