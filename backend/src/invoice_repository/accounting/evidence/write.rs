//! Versioned delivery commands. Acquire the claim before its session, as in
//! assignment replacement. Recheck access before replaying a prior receipt.
use super::*;
#[path = "write/dao.rs"]
mod dao;
use jiff::{Timestamp, tz::TimeZone};
const STALE: ReadError = ReadError::Conflict;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeliveryActionRequestInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    p_session_id: String,
    p_expected_version: i32,
    p_request_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveDeliveryDraftInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Draft {
    p_session_id: String,
    p_expected_version: i32,
    p_request_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReviewDeliveryInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Review {
    p_session_id: String,
    p_expected_version: i32,
    p_request_id: String,
    p_action: String,
    p_note: String,
}
pub(in crate::invoice_repository::accounting) async fn draft(
    db: &mut PgConnection,
    p: Draft,
) -> Result<Value> {
    let req = Request {
        p_session_id: p.p_session_id,
        p_expected_version: p.p_expected_version,
        p_request_id: p.p_request_id,
    };
    apply(db, req, "draft", p.p_payload).await
}
pub(in crate::invoice_repository::accounting) async fn review(
    db: &mut PgConnection,
    p: Review,
) -> Result<Value> {
    if !matches!(
        p.p_action.as_str(),
        "confirm" | "dispute" | "request_correction"
    ) {
        return Err(BAD);
    }
    let req = Request {
        p_session_id: p.p_session_id,
        p_expected_version: p.p_expected_version,
        p_request_id: p.p_request_id,
    };
    apply(db, req, &p.p_action, json!({"note":p.p_note})).await
}
pub(in crate::invoice_repository::accounting) async fn submit(
    db: &mut PgConnection,
    p: Request,
) -> Result<Value> {
    apply(db, p, "submit", json!({})).await
}
pub(in crate::invoice_repository::accounting) async fn customer(
    db: &mut PgConnection,
    p: Request,
) -> Result<Value> {
    apply(db, p, "customer_confirm", json!({})).await
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or(BAD)
}
fn time_value(v: &Value, k: &str) -> Result<Option<Timestamp>> {
    match v.get(k) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = crate::invoice_repository::records::parse_rfc3339(s).ok_or(BAD)?;
            if s.starts_with("0000") {
                return Err(BAD);
            }
            Timestamp::from_microsecond(
                t.as_nanosecond()
                    .div_euclid(1000)
                    .try_into()
                    .map_err(|_| BAD)?,
            )
            .map(Some)
            .map_err(|_| BAD)
        }
        _ => Err(BAD),
    }
}
fn validate(payload: &Value, correcting: bool) -> Result<Value> {
    if payload.as_object().is_none_or(|o| o.len() != 6) {
        return Err(BAD);
    }
    let outcome = field(payload, "outcome")?;
    let time_zone = field(payload, "time_zone")?;
    let notes = field(payload, "notes")?.trim();
    let reason = field(payload, "correction_reason")?.trim();
    if !matches!(
        outcome,
        "completed" | "partial" | "interrupted" | "cancelled"
    ) || time_zone.len() > 128
        || TimeZone::get(time_zone).is_err()
        || notes.chars().count() > 4000
        || reason.chars().count() > 1000
        || notes.contains('\0')
        || reason.contains('\0')
        || (outcome != "completed" && notes.chars().count() < 5)
        || (correcting && reason.chars().count() < 5)
    {
        return Err(BAD);
    }
    let start = time_value(payload, "actual_start")?;
    let end = time_value(payload, "actual_end")?;
    match (start, end) {
        (None, None) if outcome == "cancelled" => {}
        (Some(a), Some(b))
            if outcome != "cancelled" && (1..=86_400_000_000).contains(&elapsed(a, b)) => {}
        _ => return Err(BAD),
    }
    Ok(
        json!({"outcome":outcome,"actual_start":start.map(utc),"actual_end":end.map(utc),"time_zone":time_zone,"notes":notes,"correction_reason":reason}),
    )
}
async fn acquire(db: &mut PgConnection, key: &str, request: &str, action: &str) -> Result<PgRow> {
    local_context!(&mut *db, "evidence_id" => key).await?;
    crate::invoice_repository::row_dao::evidence_write_actor()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::context_dao::Lock::actor(
        "delivery-request:",
        format!(":{}", request),
    )
    .acquire(&mut *db)
    .await?;
    if !dao::lock_claim(db).await? || !dao::lock_slot(db).await? || !dao::lock_record(db).await? {
        return Err(DENIED);
    }
    let row = load(db, key).await?;
    let permitted = match action {
        "submit" | "draft" => flag(&row, "own")? && flag(&row, "teacher")?,
        "customer_confirm" => flag(&row, "member")?,
        _ => flag(&row, "manager")? && !flag(&row, "own")?,
    };
    if !permitted {
        return Err(DENIED);
    }
    Ok(row)
}

async fn insert(db: &mut PgConnection, r: &PgRow, key: &str) -> Result<String> {
    let data = serde_json::from_str::<Value>(text(r, "draft")?).map_err(|_| INVALID)?;
    let now = Timestamp::now();
    if text(r, "status")? != "draft"
        || time_value(&data, "actual_end")?.is_some_and(|t| t > now)
        || (field(&data, "outcome")? != "cancelled" && stamp(text(r, "starts_at")?)? > now)
    {
        return Err(BAD);
    }
    let revision = r
        .try_get::<Option<i32>, _>("revision")?
        .unwrap_or_default()
        .checked_add(1)
        .ok_or(INVALID)?;
    dao::insert_submission(
        db,
        key,
        dao::Submission {
            revision,
            outcome: field(&data, "outcome")?,
            start: time_value(&data, "actual_start")?.map(utc),
            end: time_value(&data, "actual_end")?.map(utc),
            zone: field(&data, "time_zone")?,
            notes: field(&data, "notes")?,
            reason: field(&data, "correction_reason")?,
            scheduled_start: text(r, "starts_at")?,
            scheduled_end: text(r, "ends_at")?,
        },
    )
    .await
}
async fn transition(
    db: &mut PgConnection,
    r: &PgRow,
    key: &str,
    action: &str,
    payload: &Value,
    version: i32,
) -> Result<()> {
    let status = text(r, "status")?;
    let latest = r.try_get::<Option<&str>, _>("id")?;
    if matches!(action, "draft" | "submit") && !can_edit(r)? {
        return Err(
            if text(r, "claim_status")? != "confirmed" || !flag(r, "active")? {
                DENIED
            } else {
                BAD
            },
        );
    }
    if action == "draft" {
        let draft = validate(payload, latest.is_some())?;
        dao::draft(db, key, draft.to_string(), version).await?;
        return Ok(());
    }
    let note = payload["note"].as_str().unwrap_or_default().trim();
    if note.chars().count() > 2000
        || note.contains('\0')
        || (matches!(action, "request_correction" | "dispute") && note.chars().count() < 5)
    {
        return Err(BAD);
    }
    let (event, submission) = if action == "submit" {
        ("submitted", insert(db, r, key).await?)
    } else {
        let decision = match action {
            "confirm" if status == "submitted" => "confirmed",
            "customer_confirm" if status == "confirmed" && !flag(r, "customer_confirmed")? => {
                "customer_confirmed"
            }
            "dispute" | "request_correction"
                if matches!(status, "submitted" | "confirmed" | "disputed") =>
            {
                if action == "dispute" {
                    "disputed"
                } else {
                    "correction_requested"
                }
            }
            _ => return Err(BAD),
        };
        (decision, latest.ok_or(BAD)?.to_owned())
    };
    let state = if event == "customer_confirmed" {
        "confirmed"
    } else {
        event
    };
    dao::transition(db, key, state, &submission, version).await?;
    let event_id = dao::save_event(db, key, &submission, event, note).await?;
    if action == "submit" {
        dao::notify_reviewers(db, &event_id).await?;
    } else {
        dao::notify_lecturer(
            db,
            text(r, "lecturer_id")?,
            format!("delivery_{event}"),
            &event_id,
        )
        .await?;
    }
    let details =
        json!({"claim_id":text(r,"claim_id")?,"submission_id":submission,"event_id":event_id});
    crate::invoice_repository::journal_dao::EVIDENCE_WRITE_AUDIT
        .record(db, format!("delivery.{action}"), key, &details)
        .await?;
    Ok(())
}
async fn apply(db: &mut PgConnection, p: Request, action: &str, payload: Value) -> Result<Value> {
    let key = id(&p.p_session_id)?;
    let req = id(&p.p_request_id)?;
    if p.p_expected_version < 0 || !payload.is_object() {
        return Err(BAD);
    }
    let row = acquire(db, &key, &req, action).await?;
    let operation = json!({"session_id":key,"expected_version":p.p_expected_version,"action":action,"payload":payload});
    if let Some((prior, receipt)) = dao::prior(db, &req).await? {
        if serde_json::from_str::<Value>(&prior).map_err(|_| INVALID)? != operation {
            return Err(BAD);
        }
        return serde_json::from_str(&receipt).map_err(|_| INVALID);
    }
    if p.p_expected_version != row.try_get::<i32, _>("version")? {
        return Err(STALE);
    }
    transition(
        db,
        &row,
        &key,
        action,
        &payload,
        p.p_expected_version.checked_add(1).ok_or(INVALID)?,
    )
    .await?;
    let result = detail(db, &key).await?;
    dao::save_ops(db, &req, &operation, &result).await?;
    Ok(result)
}
