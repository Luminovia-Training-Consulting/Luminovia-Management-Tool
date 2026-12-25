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
use crate::invoice_repository::single_capacity::SourceExt as _;
use jiff::{Timestamp, tz::TimeZone};
use sqlx::postgres::PgRow;
use std::collections::BTreeSet;
mod copy;
mod dao;
mod edit;
mod edit_dao;
pub(crate) use copy::CopyRun;
pub(super) use copy::copy_run;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ManageJobOfferInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    p_job_id: String,
    p_expected_version: i32,
    p_action: String,
    p_request_id: String,
    #[serde(default = "empty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Value>", optional))]
    p_payload: Value,
}
fn empty() -> Value {
    json!({})
}
impl Request {
    fn validate(&self, admin_override: bool) -> Result<()> {
        let fields = self.p_payload.as_object().ok_or(BAD)?;
        let allowed: &[&str] = match self.p_action.as_str() {
            "draft" | "published" | "archived" => &["reason"],
            "reopen" => &["reason", "claim_deadline"],
            "duplicate" => &["reason", "title"],
            "edit_metadata" => &["title", "description"],
            "edit" if admin_override => &[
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
                "teaching_language",
            ],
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
            if (matches!(k, "class_id" | "claim_deadline")
                || (admin_override && matches!(k, "organisation_id" | "teaching_language")))
                && value.is_null()
            {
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
                "teaching_language" if !matches!(s, "" | "de" | "en") => return Err(BAD),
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
    crate::invoice_repository::journal_dao::LIFECYCLE_EVENTS
        .record(db, action, key, &data)
        .await?;
    Ok(())
}
async fn renew(db: &mut PgConnection, key: &str, teachers: BTreeSet<String>) -> Result<()> {
    let mut missing = Vec::new();
    for user in teachers {
        let updated = crate::invoice_repository::mutation_dao::update_lifecycle_notices(
            &mut *db,
            &user,
            key,
            utc(Timestamp::now()),
        )
        .await?;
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
    admin_override: bool,
) -> Result<()> {
    let status: &str = row.try_get("status")?;
    let capacity: i32 = row.try_get("capacity")?;
    let run: Option<&str> = row.try_get("course_run_id")?;
    let action = p.p_action.as_str();
    let mut confirmed = 0;
    let mut cancelled = BTreeSet::new();
    let claims = dao::claims(db, key).await?;
    let has_claims = !claims.is_empty();
    for claim in claims {
        match claim.status.as_str() {
            "confirmed" => confirmed += 1,
            "cancelled" => {
                if action == "reopen" && capacity == 1 && status == "archived" && claim.emergency {
                    return Err(BAD);
                }
                cancelled.insert(claim.lecturer.ok_or(INVALID)?);
            }
            _ => {}
        }
    }
    if action == "published" {
        let plan = crate::invoice_repository::projection_dao::market_plans_for_id(key)
            .scalar_optional::<Option<String>>(&mut *db)
            .await?
            .flatten();
        if plan.as_deref() == Some("scheduled") {
            return Err(BAD);
        }
    }
    let staffed = action == "published" && status == "draft" && run.is_some() && confirmed > 0;
    let reviewed_start = if staffed {
        Some(publication::staffed_start(db, key, None).await?)
    } else {
        None
    };
    if action == "reopen" {
        if status == "published"
            || confirmed >= capacity
            || cancelled.is_empty()
            || reason.chars().count() < 5
        {
            return Err(BAD);
        }
    } else if !staffed
        && !(admin_override && action == "edit")
        && (confirmed > 0 || (has_claims && action != "archived"))
    {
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
    } else if reviewed_start.is_some() {
        reviewed_start
    } else {
        dao::first_slot(db, key).await?
    };
    let now = Timestamp::now();
    if deadline.zip(first).is_some_and(|(d, f)| d > f)
        || (matches!(action, "edit" | "published" | "reopen")
            && !(admin_override && action == "edit")
            && deadline.is_some_and(|d| d <= now))
        || (matches!(action, "published" | "reopen") && first.is_none_or(|t| t <= now))
    {
        return Err(BAD);
    }
    if action == "edit" {
        return edit::apply(db, key, row, patch, deadline, admin_override).await;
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
    crate::invoice_repository::jobs::job_revision_dao::transition(
        key,
        next,
        deadline.map(utc),
        p.p_expected_version.checked_add(1).ok_or(STALE)?,
        crate::invoice_repository::single_capacity::Source::Edit
            .capacity(db, key)
            .await?,
    )
    .apply(db)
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
    manage_inner(db, p, false).await
}
async fn manage_inner(db: &mut PgConnection, p: Request, admin_override: bool) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    p.validate(admin_override)?;
    let key = id(&p.p_job_id)?;
    let req = id(&p.p_request_id)?;
    let values = &p.p_payload;
    let action = &p.p_action;
    let version = p.p_expected_version;
    let payload = json!({"job_id":key,"action":action,"version":version,"values":values});
    crate::invoice_repository::context_dao::Lock::actor("job-request:", &req)
        .acquire(&mut *db)
        .await?;
    if let Some((previous, result)) = dao::receipt(db, &req).await? {
        if serde_json::from_str::<Value>(&previous).map_err(|_| INVALID)? != payload {
            return Err(STALE);
        }
        return Ok(Value::String(result));
    }
    let row = crate::invoice_repository::projection_dao::lifecycle_offer_for_id(&key)
        .row_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    if row.try_get::<i32, _>("lifecycle_version")? != version {
        return Err(STALE);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let reason = values["reason"].as_str().unwrap_or_default().trim();
    local_context!(&mut *db, "offer_revision" => "rust-v1").await?;
    let result = match action.as_str() {
        "duplicate" => copy::job(db, &key, &row, values).await?,
        "edit_metadata" => {
            if row.try_get::<&str, _>("status")? == "archived" {
                return Err(BAD);
            }
            crate::invoice_repository::jobs::job_revision_dao::rename(
                &key,
                values["title"]
                    .as_str()
                    .unwrap_or(row.try_get("title")?)
                    .trim(),
                values["description"]
                    .as_str()
                    .unwrap_or(row.try_get("description")?),
                next,
                crate::invoice_repository::single_capacity::Source::Edit
                    .capacity(db, &key)
                    .await?,
            )
            .apply(db)
            .await?;
            key.clone()
        }
        _ => {
            transition(db, &key, &row, &p, reason, admin_override).await?;
            key.clone()
        }
    };
    local_context!(&mut *db, "offer_revision" => "").await?;
    if action != "duplicate" {
        let saved: i32 =
            crate::invoice_repository::projection_dao::lifecycle_offer_for_id_details(&key)
                .scalar_one(&mut *db)
                .await?;
        if saved != next {
            return Err(STALE);
        }
    }
    let details = if admin_override {
        json!({"source_job_id":key,"prior_version":version,"reason":reason,"admin_override":true})
    } else {
        json!({"source_job_id":key,"prior_version":version,"reason":reason})
    };
    audit(db, &format!("job.lifecycle.{action}"), &result, details).await?;
    crate::invoice_repository::insert_dao::market_write_actions(
        db,
        &req,
        &payload.to_string(),
        &result,
    )
    .await?;
    Ok(Value::String(result))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Status {
    p_job_id: String,
    p_status: String,
    #[serde(default)]
    p_request_id: Option<String>,
}
/// Legacy transition for vacancies without assignment history.
pub(super) async fn set_status(db: &mut PgConnection, p: Status) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    let key = id(&p.p_job_id)?;
    let desired = p.p_status.as_str();
    if !matches!(desired, "draft" | "published" | "archived") {
        return Err(BAD);
    }
    let request = p
        .p_request_id
        .as_deref()
        .map(|raw| {
            let req = id(raw)?;
            Ok::<_, ReadError>((
                req,
                json!({"action":"set_job_status","job_id":key,"status":desired}),
            ))
        })
        .transpose()?;
    if let Some((req, payload)) = &request {
        crate::invoice_repository::context_dao::Lock::actor("job-request:", req)
            .acquire(&mut *db)
            .await?;
        if let Some((previous, result)) = dao::receipt(db, req).await? {
            if serde_json::from_str::<Value>(&previous).map_err(|_| INVALID)? != *payload
                || result != key
            {
                return Err(STALE);
            }
            return Ok(Value::Null);
        }
    }
    let (version, deadline, old_status) =
        crate::invoice_repository::projection_dao::lifecycle_offer_for_id_locked(&key)
            .record_optional::<(i32, Option<String>, String)>(&mut *db)
            .await?
            .ok_or(BAD)?;
    if crate::invoice_repository::row_dao::lifecycle_claims(&key)
        .optional(&mut *db)
        .await?
        .is_some()
    {
        return Err(BAD);
    }
    if old_status == desired {
        if let Some((req, payload)) = &request {
            crate::invoice_repository::insert_dao::market_write_actions(
                db,
                req,
                &payload.to_string(),
                &key,
            )
            .await?;
        }
        return Ok(Value::Null);
    }
    if desired == "published" {
        let first = dao::first_slot(db, &key).await?.ok_or(BAD)?;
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
    local_context!(&mut *db, "offer_revision" => "rust-v1").await?;
    let publish = desired == "published";
    if publish {
        events::arm(db).await?;
    }
    crate::invoice_repository::authoring::offer(db, &key, desired).await?;
    let n = crate::invoice_repository::jobs::job_revision_dao::status(
        &key,
        desired,
        version.checked_add(1).ok_or(STALE)?,
        crate::invoice_repository::single_capacity::Source::Edit
            .capacity(db, &key)
            .await?,
    )
    .apply(db)
    .await?;
    crate::invoice_repository::authoring::clear(db).await?;
    if n != 1 {
        return Err(STALE);
    }
    if publish {
        events::finish(db, &key, true, old_status == "draft").await?;
    }
    audit(db, &format!("job.status.{desired}"), &key, json!({})).await?;
    if let Some((req, payload)) = &request {
        crate::invoice_repository::insert_dao::market_write_actions(
            db,
            req,
            &payload.to_string(),
            &key,
        )
        .await?;
    }
    Ok(Value::Null)
}

/// A nested staff edit shares this transaction, validation and audit trail.
pub(super) async fn staff_edit(
    db: &mut PgConnection,
    key: &str,
    action: &str,
    values: Value,
) -> Result<()> {
    let version: i32 =
        crate::invoice_repository::projection_dao::lifecycle_offer_for_id_details(key)
            .scalar_one(&mut *db)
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
    admin_override: bool,
) -> Result<()> {
    manage_inner(
        db,
        Request {
            p_job_id: key.to_owned(),
            p_expected_version: version,
            p_action: "edit".into(),
            p_request_id: req.to_owned(),
            p_payload: patch,
        },
        admin_override,
    )
    .await?;
    Ok(())
}
