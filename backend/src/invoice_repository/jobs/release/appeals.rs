use super::*;
mod dao;
mod wire_read_dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentWithdrawalCasesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Cases {
    p_history: bool,
    p_after_at: Option<String>,
    p_after_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentRemovalAppealsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_pending: bool,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SubmitAssignmentRemovalAppealInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Submit {
    p_claim_id: String,
    p_reason: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ReviewAssignmentRemovalAppealInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Review {
    p_claim_id: String,
    p_reason: String,
    p_approve: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Setting {
    p_mode: String,
    p_lead_hours: i32,
    p_expected_revision: i32,
}
fn cursor(at: Option<String>, key: Option<String>) -> Result<(Option<String>, Option<String>)> {
    if at.is_some() != key.is_some() {
        return Err(BAD);
    }
    Ok((
        publish::when(at.as_deref())?.map(|t| t.to_string()),
        key.as_deref().map(id).transpose()?,
    ))
}
pub(in crate::invoice_repository::jobs) async fn settings(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    let (mode, hours, version) = wire_read_dao::settings(db).await?.ok_or(DENIED)?;
    Ok(json!({"mode":mode,"lead_hours":hours,"revision":version}))
}
pub(in crate::invoice_repository::jobs) async fn save(
    db: &mut PgConnection,
    p: Setting,
) -> Result<Value> {
    authorize(db, Scope::Manager, true).await?;
    if !matches!(
        p.p_mode.as_str(),
        "scheduled" | "on_confirmation" | "management_only"
    ) || !(0..=8760).contains(&p.p_lead_hours)
        || p.p_expected_revision < 0
    {
        return Err(BAD);
    }
    let next = p.p_expected_revision.checked_add(1).ok_or(BAD)?;
    if dao::save(db, &p.p_mode, p.p_lead_hours, p.p_expected_revision, next).await? != 1 {
        return Err(STALE);
    }
    Ok(json!({"mode":p.p_mode,"lead_hours":p.p_lead_hours,"revision":next}))
}
pub(in crate::invoice_repository::jobs) async fn cases(
    db: &mut PgConnection,
    p: Cases,
) -> Result<Value> {
    let (at, key) = cursor(p.p_after_at, p.p_after_id)?;
    let manager = wire_read_dao::manager(db).await?.ok_or(DENIED)?;
    let rows = wire_read_dao::cases(db, p.p_history, at, key).await?;
    let starts = if manager && !p.p_history {
        super::starts::load(db, &rows, "claim_id").await?
    } else {
        Default::default()
    };
    let now = Timestamp::now();
    let mut items = vec![];
    let mut next = Value::Null;
    for r in rows.iter().take(200) {
        let key = text(r, "id")?;
        let created = instant(text(r, "created_at")?)?;
        let resolved = r
            .try_get::<Option<&str>, _>("resolved_at")?
            .map(instant)
            .transpose()?;
        if items.len() == 199 && rows.len() > 200 {
            next = json!({"at":resolved.as_ref().unwrap_or(&created),"id":key});
        }
        items.push(json!({"id":key,"claim_id":text(r,"claim_id")?,"job_id":text(r,"job_id")?,"job_title":text(r,"title")?,"lecturer_name":text(r,"display_name")?,
   "status":text(r,"status")?,"created_at":created,"resolved_at":resolved,"can_review":reviewable(r,manager,now,starts.get(text(r,"claim_id")?).copied())?}));
    }
    Ok(json!({"items":items,"next_cursor":next}))
}
pub(in crate::invoice_repository::jobs) async fn page(
    db: &mut PgConnection,
    p: Page,
) -> Result<Value> {
    authorize(db, Scope::Manager, false).await?;
    let (at, key) = cursor(p.p_before_at, p.p_before_id)?;
    let rows = wire_read_dao::page(db, p.p_pending, at, key).await?;
    let mut items = vec![];
    for r in rows {
        items.push(json!({"claim_id":text(&r,"claim_id")?,"job_id":text(&r,"job_id")?,"title":text(&r,"title")?,"display_name":text(&r,"display_name")?,
   "removal_reason":r.try_get::<Option<&str>,_>("removal_reason")?,"reason":text(&r,"reason")?,"created_at":instant(text(&r,"created_at")?)?,
   "decision":r.try_get::<Option<bool>,_>("decision")?,"decision_reason":r.try_get::<Option<&str>,_>("decision_reason")?}));
    }
    Ok(Value::Array(items))
}
async fn lock(db: &mut PgConnection, key: &str, role: Scope) -> Result<String> {
    authorize(db, role, true).await?;
    local_context!(&mut *db, "appeal_id" => key).await?;
    dao::owner(db).await?.ok_or(DENIED)
}
pub(in crate::invoice_repository::jobs) async fn submit(
    db: &mut PgConnection,
    p: Submit,
) -> Result<Value> {
    let key = id(&p.p_claim_id)?;
    let why = reason(&p.p_reason, 5)?;
    let owner = lock(db, &key, Scope::Teacher).await?;
    let events = bounded(wire_read_dao::events(db).await?)?;
    let mut event = None;
    for r in events {
        if r.try_get::<Option<&str>, _>(2)?
            .is_some_and(|s| !s.trim().is_empty())
        {
            if r.try_get::<Option<&str>, _>(1)?.is_none_or(|a| a == owner) {
                return Err(DENIED);
            }
            event = Some(r.try_get::<String, _>(0)?);
            break;
        }
    }
    let removal = event.ok_or(DENIED)?;
    if let Some((old, note)) = wire_read_dao::own(db).await? {
        return if old == removal && note == why {
            Ok(Value::Null)
        } else {
            Err(STALE)
        };
    }
    dao::submit(db, &key, &removal, why).await?;
    crate::invoice_repository::notification_create::Notice::Appeal
        .insert(db, &key)
        .await?;
    Ok(Value::Null)
}
pub(in crate::invoice_repository::jobs) async fn review(
    db: &mut PgConnection,
    p: Review,
) -> Result<Value> {
    let key = id(&p.p_claim_id)?;
    let why = reason(&p.p_reason, 5)?;
    let owner = lock(db, &key, Scope::Manager).await?;
    let row = dao::review(db).await?.ok_or(BAD)?;
    if let Some(decision) = row.try_get::<Option<bool>, _>(0)? {
        return if decision == p.p_approve
            && row.try_get::<&str, _>(1)? == why
            && row.try_get::<bool, _>(2)?
        {
            Ok(Value::Null)
        } else {
            Err(STALE)
        };
    }
    let reviewed = jiff::Timestamp::now().to_string();
    if dao::decide(db, p.p_approve, why, &reviewed).await? != 1 {
        return Err(STALE);
    }
    crate::invoice_repository::journal_dao::appeal_write_audit(
        &mut *db,
        &key,
        &(json!({"approved":p.p_approve}).to_string()),
    )
    .await?;
    if dao::refresh(db, &owner, &key, &reviewed).await? == 0 {
        crate::invoice_repository::notification_create::Notice::AppealDecision { user: &owner }
            .insert(db, &key)
            .await?;
    }
    Ok(Value::Null)
}
