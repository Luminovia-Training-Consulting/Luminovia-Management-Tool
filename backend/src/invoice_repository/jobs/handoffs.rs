//! Existing waitlist entries remain readable and removable. Closed lists
//! must never take new sign-ups, even when the offer reopens.
use super::{
    super::{
        period::{bounded, stamp},
        subject::Profile,
    },
    *,
};
use jiff::Timestamp;
use std::collections::HashMap;
#[path = "handoffs/dao.rs"]
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetJobWaitlistInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Leave {
    p_job_id: String,
    p_join: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "JobSubstitutionsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Filter {
    p_job_id: Option<String>,
}

fn interest(key: &str, title: &str, joined: bool) -> Value {
    json!({"job_id":key,"title":title,"joined":joined,"available":false,"can_join":false})
}
async fn load(db: &mut PgConnection, key: Option<&str>) -> Result<Vec<Value>> {
    authorize(db, Scope::Teacher, false).await?;
    let rows = dao::load_rows(db, key).await?;
    let mut ids = Vec::new();
    for r in &rows {
        if !r.try_get::<bool, _>("visible")?
            && matches!(r.try_get::<&str, _>("status")?, "published" | "filled")
        {
            ids.push(r.try_get::<&str, _>("job_id")?)
        }
    }
    let mut ends = HashMap::<String, Timestamp>::new();
    let profile = if ids.is_empty() {
        None
    } else {
        let topics = bounded(dao::subjects(db, &ids).await?)?;
        for (job, time) in bounded(dao::times(db, &ids).await?)? {
            let end = stamp(&time)?;
            ends.entry(job)
                .and_modify(|t| *t = (*t).max(end))
                .or_insert(end);
        }
        Some(Profile::from_topics(db, topics).await?)
    };
    let mut out = vec![];
    for r in &rows {
        let job: &str = r.try_get("job_id")?;
        let visible = r.try_get::<bool, _>("visible")?
            || match (profile.as_ref(), ends.get(job)) {
                (Some(p), Some(t)) => p.matches(job, r, *t)?,
                _ => false,
            };
        let mut item = interest(job, if visible { r.try_get("title")? } else { "" }, true);
        if key.is_none() {
            item["joined_at"] = json!(instant(r.try_get("joined_at")?)?)
        }
        out.push(item);
    }
    Ok(out)
}
pub(super) async fn waiting(db: &mut PgConnection, p: Job) -> Result<Value> {
    load(db, Some(&id(&p.p_job_id)?)).await?.pop().ok_or(DENIED)
}
pub(super) async fn list(db: &mut PgConnection, _: Empty) -> Result<Value> {
    Ok(Value::Array(load(db, None).await?))
}
pub(super) async fn leave(db: &mut PgConnection, p: Leave) -> Result<Value> {
    if p.p_join {
        return Err(BAD);
    }
    let key = id(&p.p_job_id)?;
    dao::leave(db, &key).await?;
    Ok(interest(&key, "", false))
}
pub(super) async fn substitutions(db: &mut PgConnection, p: Filter) -> Result<Value> {
    let job = p.p_job_id.as_deref().map(id).transpose()?;
    if let Some(key) = &job {
        let (manager, owns_claim) = dao::job_access(db, key).await?;
        let allowed = manager || owns_claim;
        if !allowed {
            return Err(DENIED);
        }
    }
    let mut values = vec![];
    let now = Timestamp::now();
    for r in dao::substitution_rows(db, job.as_deref()).await? {
        let flag = |name: &str| r.try_get::<bool, _>(name);
        let text = |name: &str| r.try_get::<&str, _>(name);
        let protected = r.try_get::<Option<&str>, _>("quote")?;
        let raw = match protected {
            Some(raw) => raw,
            None => text("terms")?,
        };
        let mut quote = serde_json::from_str::<Value>(raw).map_err(|_| INVALID)?;
        if !quote.is_object() {
            return Err(INVALID);
        }
        if protected.is_none() {
            for field in [
                "amount",
                "total_amount",
                "currency",
                "rate_unit",
                "terms",
                "terms_version",
            ] {
                quote[field] = Value::Null
            }
        }
        if !flag("released")? {
            quote["customer_name"] = json!("");
            quote["location"] = json!("")
        }
        let mut status = text("status")?;
        if status == "pending" && stamp(text("expires_at")?)? <= now {
            status = "expired"
        }
        let pending = status == "pending";
        let mut value = json!({"quote":quote,"quote_hash":r.try_get::<Option<&str>,_>("quote_hash")?,"status":status,
 "created_at":instant(text("created_at")?)?,"expires_at":instant(text("expires_at")?)?,
 "accepted_claim_id":r.try_get::<Option<&str>,_>("accepted_claim_id")?,
 "can_accept":pending&&flag("priced")?&&flag("recipient")?,"can_withdraw":pending&&(flag("proposer")?||flag("original")?||flag("manager")?)});
        for field in [
            "id",
            "job_id",
            "original_claim_id",
            "target_user_id",
            "target_name",
            "proposer_name",
            "reason",
        ] {
            value[field] = json!(text(field)?)
        }
        values.push(value);
    }
    Ok(Value::Array(values))
}
