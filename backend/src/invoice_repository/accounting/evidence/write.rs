//! Versioned delivery commands. Acquire the claim before its session, as in
//! assignment replacement. Recheck access before replaying a prior receipt.
use super::*;
use jiff::{Timestamp, tz::TimeZone};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
const STALE: ReadError = ReadError::Conflict;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::accounting) struct Request {
    p_session_id: String,
    p_expected_version: i32,
    p_request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::accounting) struct Draft {
    p_session_id: String,
    p_expected_version: i32,
    p_request_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::accounting) struct Review {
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
            let t = OffsetDateTime::parse(s, &Rfc3339).map_err(|_| BAD)?;
            if !(1..=9999).contains(&t.year()) {
                return Err(BAD);
            }
            Timestamp::from_microsecond((t.unix_timestamp_nanos().div_euclid(1000)) as i64)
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
    sqlx::query("select set_config('luminovia.evidence_id',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.evidence_write_actor for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('delivery-request:'||auth.uid()::text||':'||$1,0))").bind(request).execute(&mut *db).await?;
    for query in [
        "select id from private.evidence_write_claim for update",
        "select id from private.evidence_write_slot for update",
        "select session_id from private.evidence_write_record for update",
    ] {
        sqlx::query(query)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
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
    Ok(sqlx::query_scalar("insert into private.evidence_write_sub(session_id,revision,lecturer_id,outcome,actual_start,actual_end,time_zone,notes,correction_reason,scheduled_start,scheduled_end)
 values($1::text::uuid,$2,auth.uid(),$3,$4::text::timestamptz,$5::text::timestamptz,$6,$7,$8,$9::text::timestamptz,$10::text::timestamptz) returning id::text")
 .bind(key).bind(revision).bind(field(&data,"outcome")?).bind(time_value(&data,"actual_start")?.map(utc)).bind(time_value(&data,"actual_end")?.map(utc))
 .bind(field(&data,"time_zone")?).bind(field(&data,"notes")?).bind(field(&data,"correction_reason")?).bind(text(r,"starts_at")?).bind(text(r,"ends_at")?).fetch_one(db).await?)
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
        sqlx::query("update private.evidence_write_record set draft=$2::text::jsonb,status='draft',version=$3,updated_at=clock_timestamp() where session_id=$1::text::uuid returning version").bind(key).bind(draft.to_string()).bind(version).fetch_optional(db).await?.ok_or(STALE)?;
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
    sqlx::query("update private.evidence_write_record set status=$2,latest_submission_id=$3::text::uuid,version=$4,updated_at=clock_timestamp() where session_id=$1::text::uuid returning version")
 .bind(key).bind(state).bind(&submission).bind(version).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    let event_id:String=sqlx::query_scalar("insert into private.evidence_write_event(session_id,submission_id,actor_id,action,note) values($1::text::uuid,$2::text::uuid,auth.uid(),$3,$4) returning id::text")
 .bind(key).bind(&submission).bind(event).bind(note).fetch_one(&mut *db).await?;
    if action == "submit" {
        sqlx::query("insert into private.evidence_write_notify(user_id,kind,resource_id) select id,'delivery_submitted',$1::text::uuid from private.evidence_reviewers on conflict do nothing").bind(&event_id).execute(&mut *db).await?;
    } else {
        sqlx::query("insert into private.evidence_write_notify(user_id,kind,resource_id) values($1::text::uuid,$2,$3::text::uuid) on conflict do nothing")
 .bind(text(r,"lecturer_id")?).bind(format!("delivery_{event}")).bind(&event_id).execute(&mut *db).await?;
    }
    let details =
        json!({"claim_id":text(r,"claim_id")?,"submission_id":submission,"event_id":event_id});
    sqlx::query("insert into private.evidence_write_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,$3::text::jsonb)").bind(format!("delivery.{action}")).bind(key).bind(details.to_string()).execute(db).await?;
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
    if let Some((prior,receipt))=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.evidence_write_ops where actor_id=auth.uid() and request_id=$1::text::uuid").bind(&req).fetch_optional(&mut *db).await?{
 if serde_json::from_str::<Value>(&prior).map_err(|_|INVALID)?!=operation{return Err(BAD)}
 return serde_json::from_str(&receipt).map_err(|_|INVALID)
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
    let result = render(&load(db, &key).await?)?;
    sqlx::query("insert into private.evidence_write_ops(actor_id,request_id,payload,result) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)").bind(req).bind(operation.to_string()).bind(result.to_string()).execute(db).await?;
    Ok(result)
}
