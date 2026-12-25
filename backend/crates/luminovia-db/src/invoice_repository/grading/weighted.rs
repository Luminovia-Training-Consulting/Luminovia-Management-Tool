use super::*;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CourseWeightedGradebookInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_run_id: String,
    p_user_id: Option<String>,
    p_before_revision: Option<i32>,
}

pub(super) async fn policy(db: &mut PgConnection) -> Result<Value> {
    let version = wire_read_dao::policy_version(db).await?;
    let row = if let Some(version) = version {
        wire_read_dao::policy(db, version).await?
    } else {
        None
    };
    let Some(r) = row else { return Ok(Value::Null) };
    Ok(
        json!({"version":int(&r,"version")?,"threshold":int(&r,"threshold")?,"missing_required":text(&r,"missing_required")?,
 "separate_reviewer":flag(&r,"separate_reviewer")?,"items":parse(&text(&r,"items")?)?,"categories":parse(&text(&r,"categories")?)?,"created_at":time(&r,"created_at")?}),
    )
}
pub(super) async fn sources(db: &mut PgConnection) -> Result<Vec<Value>> {
    let mut out: Vec<_> = ["quiz", "exam", "text_exam"]
        .into_iter()
        .map(|key| json!({"key":key,"label":null}))
        .collect();
    let rows: Vec<(String, String)> = crate::invoice_repository::projection_dao::grading_sources()
        .record_all(db)
        .await?;
    for (key, label) in rows {
        out.push(json!({"key":key,"label":label}));
    }
    Ok(out)
}
pub(super) async fn exemptions(db: &mut PgConnection, version: i32) -> Result<Value> {
    let mut out = json!({});
    let rows = wire_read_dao::exemptions(db, version).await?;
    for r in rows {
        out[text(&r, "item_key")?] = json!({"revision":int(&r,"revision")?,"excused":flag(&r,"excused")?,"reason":text(&r,"reason")?});
    }
    Ok(out)
}
pub(super) async fn draft(db: &mut PgConnection) -> Result<Value> {
    let revision = wire_read_dao::review_revision(db).await?;
    let row = if let Some(revision) = revision {
        wire_read_dao::review(db, revision).await?
    } else {
        None
    };
    let Some(r) = row else { return Ok(Value::Null) };
    Ok(
        json!({"revision":int(&r,"revision")?,"policy_version":int(&r,"policy_version")?,"prior_release":int(&r,"prior_release")?,
 "fingerprint":text(&r,"fingerprint")?,"reviewed_at":time(&r,"reviewed_at")?,"own_review":flag(&r,"own_review")?,"reason":text(&r,"reason")?}),
    )
}
pub(super) async fn latest(db: &mut PgConnection) -> Result<i32> {
    Ok(wire_read_dao::latest(db)
        .await?
        .map(|r| int(&r, "revision"))
        .transpose()?
        .unwrap_or(0))
}
pub(super) async fn page(db: &mut PgConnection, q: Page) -> Result<Value> {
    let ctx = Context::load(db, &q.p_run_id).await?;
    if q.p_before_revision.is_some_and(|x| x < 1) {
        return Err(BAD);
    }
    let mut target = q.p_user_id.as_deref().map(id).transpose()?;
    if !ctx.staff && target.is_none() {
        target = Some(ctx.actor.clone())
    }
    let mut history = Vec::new();
    let mut next = None;
    let mut release = 0;
    if let Some(person) = &target {
        ctx.subject(db, person).await?;
        release = latest(db).await?;
        let mut rows = wire_read_dao::history(db, q.p_before_revision).await?;
        if rows.len() > 20 {
            next = Some(int(&rows[19], "revision")?);
            rows.truncate(20)
        }
        for r in rows {
            history.push(json!({"revision":int(&r,"revision")?,"released_at":time(&r,"released_at")?,"result":parse(&text(&r,"result")?)?,"reason":optional(&r,"reason")?}))
        }
    }
    let mut payload = json!({"can_manage":ctx.manage,"policy":null,"sources":[],"preview":null,"fingerprint":null,"review":null,
 "exemptions":{},"latest_release":release,"history":history,"next_before":next});
    if ctx.staff {
        let active = policy(db).await?;
        payload["sources"] = Value::Array(sources(db).await?);
        if target.is_some() && !active.is_null() {
            let version = active["version"].as_i64().ok_or(INVALID)? as i32;
            let exceptions = exemptions(db, version).await?;
            let calculated = snapshot::calculate(db, &active, &exceptions).await?;
            payload["preview"] = calculated.preview;
            payload["fingerprint"] = json!(calculated.fingerprint);
            payload["review"] = draft(db).await?;
            payload["exemptions"] = exceptions;
        }
        payload["policy"] = active;
    }
    Ok(payload)
}
