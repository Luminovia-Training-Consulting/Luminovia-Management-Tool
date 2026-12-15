//! Reviewed job edits and transitions. Each command owns a single transaction,
//! including the idempotency receipt, linked course, notices and audit record.
use super::{
    super::{
        exchange::{publication, schedule},
        period::{bounded, stamp, utc},
    },
    *,
};
use crate::invoice_repository::publication as events;
use jiff::{Timestamp, tz::TimeZone};
use sqlx::postgres::PgRow;
use std::collections::BTreeSet;
mod copy;
mod edit;
pub(super) use copy::{CopyRun, copy_run};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    p_job_id: String,
    p_expected_version: i32,
    p_action: String,
    p_request_id: String,
    #[serde(default = "empty")]
    p_payload: Value,
}
fn empty() -> Value {
    json!({})
}
impl Request {
    fn validate(&self) -> Result<()> {
        let fields = self.p_payload.as_object().ok_or(BAD)?;
        let allowed: &[&str] = match self.p_action.as_str() {
            "draft" | "published" | "archived" => &["reason"],
            "reopen" => &["reason", "claim_deadline"],
            "duplicate" => &["reason", "title"],
            "edit_metadata" => &["title", "description"],
            "edit" => &[
                "reason",
                "title",
                "description",
                "location",
                "terms",
                "claim_deadline",
                "organisation_id",
                "class_id",
                "course_template_id",
                "time_zone",
                "delivery_type",
                "sessions",
                "topic_ids",
            ],
            _ => return Err(BAD),
        };
        for (name, value) in fields {
            let k = name.as_str();
            if !allowed.contains(&k) {
                return Err(BAD);
            }
            if matches!(k, "sessions" | "topic_ids") {
                if !value.is_array() {
                    return Err(BAD);
                }
                continue;
            }
            if matches!(k, "class_id" | "claim_deadline") && value.is_null() {
                continue;
            }
            let s = value.as_str().ok_or(BAD)?;
            if s.contains('\0') {
                return Err(BAD);
            }
            match k {
                "title" if !(1..=200).contains(&s.trim().chars().count()) => return Err(BAD),
                "reason" if s.trim().chars().count() > 1000 => return Err(BAD),
                "description" | "terms" if s.chars().count() > 12000 => return Err(BAD),
                "location" if s.chars().count() > 500 => return Err(BAD),
                "delivery_type" if !matches!(s, "online" | "onsite") => return Err(BAD),
                "time_zone" if TimeZone::get(s).is_err() => return Err(BAD),
                "course_template_id" | "organisation_id" | "class_id" => {
                    id(s)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, data: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::LIFECYCLE_EVENTS)
        .bind(action)
        .bind(key)
        .bind(data.to_string())
        .execute(db)
        .await?;
    Ok(())
}
// Retrieve just the first fact through the timestamp index. Both publication
// paths evaluate the time boundary in Rust.
async fn first_slot(db: &mut PgConnection, key: &str) -> Result<Option<Timestamp>> {
    sqlx::query_scalar::<_,String>("select starts_at::text from private.lifecycle_slots s where job_id=$1::text::uuid order by s.starts_at limit 1")
    .bind(key).fetch_optional(db).await?.as_deref().map(stamp).transpose()
}
async fn renew(db: &mut PgConnection, key: &str, teachers: BTreeSet<String>) -> Result<()> {
    let mut missing = Vec::new();
    for user in teachers {
        let updated=sqlx::query("update private.lifecycle_notices set read_at=null,created_at=$3::text::timestamptz where user_id=$1::text::uuid and kind='job_reopened' and resource_id=$2::text::uuid")
 .bind(&user).bind(key).bind(utc(Timestamp::now())).execute(&mut *db).await?;
        if updated.rows_affected() == 0 {
            missing.push(user);
        }
    }
    if !missing.is_empty() {
        crate::invoice_repository::notification_create::Notice::Reopened { people: &missing }
            .insert(db, key)
            .await?;
    }
    Ok(())
}
async fn transition(
    db: &mut PgConnection,
    key: &str,
    row: &PgRow,
    p: &Request,
    reason: &str,
) -> Result<()> {
    let status: &str = row.try_get("status")?;
    let capacity: i32 = row.try_get("capacity")?;
    let run: Option<&str> = row.try_get("course_run_id")?;
    let action = p.p_action.as_str();
    let mut confirmed = 0;
    let mut cancelled = BTreeSet::new();
    let claims=bounded(sqlx::query("select status,lecturer_id::text,exists(select from private.lifecycle_emergency e where e.source_claim_id=c.id) emergency from private.lifecycle_claims c where job_id=$1::text::uuid limit 50001").bind(key).fetch_all(&mut *db).await?)?;
    for claim in &claims {
        match claim.try_get::<&str, _>(0)? {
            "confirmed" => confirmed += 1,
            "cancelled" => {
                if action == "reopen"
                    && capacity == 1
                    && status == "archived"
                    && claim.try_get::<bool, _>(2)?
                {
                    return Err(BAD);
                }
                cancelled.insert(claim.try_get::<String, _>(1)?);
            }
            _ => {}
        }
    }
    if action == "published" {
        let plan = sqlx::query_scalar::<_, Option<String>>(
            "select state::text from private.market_plans where id=$1::text::uuid",
        )
        .bind(key)
        .fetch_optional(&mut *db)
        .await?
        .flatten();
        if plan.as_deref() == Some("scheduled") {
            return Err(BAD);
        }
    }
    let staffed = action == "published" && status == "draft" && run.is_some() && confirmed > 0;
    if staffed {
        let preview = publication::preview(
            db,
            publication::Request {
                p_job_id: key.into(),
            },
        )
        .await?;
        if preview["ready"] != true {
            return Err(BAD);
        }
    } else if action == "reopen" {
        if status == "published"
            || confirmed >= capacity
            || cancelled.is_empty()
            || reason.chars().count() < 5
        {
            return Err(BAD);
        }
    } else if confirmed > 0 || (!claims.is_empty() && action != "archived") {
        return Err(BAD);
    }
    let patch = &p.p_payload;
    let deadline = if let Some(value) = patch.get("claim_deadline") {
        publish::when(value.as_str().filter(|s| !s.is_empty()))?
    } else {
        row.try_get::<Option<&str>, _>("claim_deadline")?
            .map(stamp)
            .transpose()?
    };
    let first = if let Some(times) = patch.get("sessions") {
        let slots = schedule(times, false)?;
        if slots.is_empty() || slots.windows(2).any(|p| p[0].1 > p[1].0) {
            return Err(BAD);
        }
        Some(Timestamp::from_microsecond(slots[0].0).map_err(|_| BAD)?)
    } else {
        first_slot(db, key).await?
    };
    let now = Timestamp::now();
    if deadline.zip(first).is_some_and(|(d, f)| d > f)
        || (matches!(action, "edit" | "published" | "reopen") && deadline.is_some_and(|d| d <= now))
        || (matches!(action, "published" | "reopen") && first.is_none_or(|t| t <= now))
    {
        return Err(BAD);
    }
    if action == "edit" {
        return edit::apply(db, key, row, patch, deadline).await;
    }
    let next = match action {
        "published" if confirmed >= capacity => "filled",
        "reopen" => "published",
        s => s,
    };
    let changed = next == "published"
        && (status != next
            || row
                .try_get::<Option<&str>, _>("claim_deadline")?
                .map(stamp)
                .transpose()?
                != deadline);
    if changed {
        events::arm(db).await?;
    }
    crate::invoice_repository::authoring::offer(db, key, next).await?;
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_LIFECYCLE_OFFER_2)
        .bind(key)
        .bind(next)
        .bind(deadline.map(utc))
        .bind(p.p_expected_version.checked_add(1).ok_or(STALE)?)
        .bind(
            crate::invoice_repository::single_capacity::Source::Edit
                .capacity(db, key)
                .await?,
        )
        .execute(&mut *db)
        .await?;
    crate::invoice_repository::authoring::clear(db).await?;
    if action == "reopen" {
        renew(db, key, cancelled).await?
    }
    if changed {
        events::finish(db, key, true, status == "draft").await?;
    }
    Ok(())
}
pub(super) async fn manage(db: &mut PgConnection, p: Request) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    p.validate()?;
    let key = id(&p.p_job_id)?;
    let req = id(&p.p_request_id)?;
    let values = &p.p_payload;
    let action = &p.p_action;
    let version = p.p_expected_version;
    let payload = json!({"job_id":key,"action":action,"version":version,"values":values});
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('job-request:'||auth.uid()::text||$1,0))",
    )
    .bind(&req)
    .execute(&mut *db)
    .await?;
    if let Some((previous,result))=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.market_write_actions where actor_id=auth.uid() and request_id=$1::text::uuid").bind(&req).fetch_optional(&mut *db).await?{
 if serde_json::from_str::<Value>(&previous).map_err(|_|INVALID)?!=payload{return Err(STALE)}
 return Ok(Value::String(result))
 }
    let row=sqlx::query("select id::text,status,lifecycle_version,terms_version,course_run_id::text,title,description,customer_name,delivery_type,location,time_zone,terms,claim_deadline::text,capacity::int,company_internal from private.lifecycle_offer where id=$1::text::uuid for update")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    if row.try_get::<i32, _>("lifecycle_version")? != version {
        return Err(STALE);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let reason = values["reason"].as_str().unwrap_or_default().trim();
    sqlx::query("select set_config('luminovia.offer_revision','rust-v1',true)")
        .execute(&mut *db)
        .await?;
    let result = match action.as_str() {
        "duplicate" => copy::job(db, &key, &row, values).await?,
        "edit_metadata" => {
            if row.try_get::<&str, _>("status")? == "archived" {
                return Err(BAD);
            }
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_LIFECYCLE_OFFER_3,
            )
            .bind(&key)
            .bind(
                values["title"]
                    .as_str()
                    .unwrap_or(row.try_get("title")?)
                    .trim(),
            )
            .bind(
                values["description"]
                    .as_str()
                    .unwrap_or(row.try_get("description")?),
            )
            .bind(next)
            .bind(
                crate::invoice_repository::single_capacity::Source::Edit
                    .capacity(db, &key)
                    .await?,
            )
            .execute(&mut *db)
            .await?;
            key.clone()
        }
        _ => {
            transition(db, &key, &row, &p, reason).await?;
            key.clone()
        }
    };
    sqlx::query("select set_config('luminovia.offer_revision','',true)")
        .execute(&mut *db)
        .await?;
    if action != "duplicate" {
        let saved: i32 = sqlx::query_scalar(
            "select lifecycle_version from private.lifecycle_offer where id=$1::text::uuid",
        )
        .bind(&key)
        .fetch_one(&mut *db)
        .await?;
        if saved != next {
            return Err(STALE);
        }
    }
    audit(
        db,
        &format!("job.lifecycle.{action}"),
        &result,
        json!({"source_job_id":key,"prior_version":version,"reason":reason}),
    )
    .await?;
    sqlx::query("insert into private.market_write_actions(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)")
 .bind(req).bind(payload.to_string()).bind(&result).execute(db).await?;
    Ok(Value::String(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    p_job_id: String,
    p_status: String,
}
/// Legacy transition for vacancies without assignment history.
pub(super) async fn set_status(db: &mut PgConnection, p: Status) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let key = id(&p.p_job_id)?;
    let desired = p.p_status.as_str();
    if !matches!(desired, "draft" | "published" | "archived") {
        return Err(BAD);
    }
    let (version,deadline,old_status)=sqlx::query_as::<_,(i32,Option<String>,String)>("select lifecycle_version,claim_deadline::text,status from private.lifecycle_offer where id=$1::text::uuid for update")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    if sqlx::query("select id from private.lifecycle_claims where job_id=$1::text::uuid")
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(BAD);
    }
    if desired == "published" {
        let first = first_slot(db, &key).await?.ok_or(BAD)?;
        let now = Timestamp::now();
        if first <= now
            || deadline
                .as_deref()
                .map(stamp)
                .transpose()?
                .is_some_and(|v| v <= now)
        {
            return Err(BAD);
        }
    }
    sqlx::query("select set_config('luminovia.offer_revision','rust-v1',true)")
        .execute(&mut *db)
        .await?;
    let publish = desired == "published" && old_status != desired;
    if publish {
        events::arm(db).await?;
    }
    crate::invoice_repository::authoring::offer(db, &key, desired).await?;
    let n = sqlx::query(
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_LIFECYCLE_OFFER_4,
    )
    .bind(&key)
    .bind(desired)
    .bind(version.checked_add(1).ok_or(STALE)?)
    .bind(
        crate::invoice_repository::single_capacity::Source::Edit
            .capacity(db, &key)
            .await?,
    )
    .execute(&mut *db)
    .await?;
    crate::invoice_repository::authoring::clear(db).await?;
    if n.rows_affected() != 1 {
        return Err(STALE);
    }
    if publish {
        events::finish(db, &key, true, old_status == "draft").await?;
    }
    audit(db, &format!("job.status.{desired}"), &key, json!({})).await?;
    Ok(Value::Null)
}

/// A nested staff edit shares this transaction, validation and audit trail.
pub(super) async fn staff_edit(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    values: Value,
) -> Result<()> {
    let version: i32 = sqlx::query_scalar(
        "select lifecycle_version from private.lifecycle_offer where id=$1::text::uuid",
    )
    .bind(key)
    .fetch_one(&mut *db)
    .await?;
    let request = crate::invoice_repository::request_keys::fresh()?;
    manage(
        db,
        Request {
            p_job_id: key.into(),
            p_action: action.into(),
            p_request_id: request,
            p_expected_version: version,
            p_payload: values,
        },
    )
    .await?;
    Ok(())
}

pub(super) async fn linked(
    db: &mut PgConnection,
    key: &str,
    version: i32,
    req: &str,
    patch: Value,
) -> Result<()> {
    manage(
        db,
        Request {
            p_job_id: key.to_owned(),
            p_expected_version: version,
            p_action: "edit".into(),
            p_request_id: req.to_owned(),
            p_payload: patch,
        },
    )
    .await?;
    Ok(())
}
