use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Cases {
    p_history: bool,
    p_after_at: Option<String>,
    p_after_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Page {
    p_pending: bool,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Submit {
    p_claim_id: String,
    p_reason: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Review {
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
    let (mode, hours, version): (String, i32, i32) =
        sqlx::query_as("select mode,lead_hours,revision from private.appeal_policy")
            .fetch_optional(db)
            .await?
            .ok_or(DENIED)?;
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
    if sqlx::query("update private.appeal_write_policy set mode=$1,lead_hours=$2,revision=$3 where revision=$4").bind(&p.p_mode).bind(p.p_lead_hours).bind(next).bind(p.p_expected_revision).execute(db).await?.rows_affected()!=1{return Err(STALE);}
    Ok(json!({"mode":p.p_mode,"lead_hours":p.p_lead_hours,"revision":next}))
}
pub(in crate::invoice_repository::jobs) async fn cases(
    db: &mut PgConnection,
    p: Cases,
) -> Result<Value> {
    let (at, key) = cursor(p.p_after_at, p.p_after_id)?;
    let manager: bool = sqlx::query_scalar("select manager from private.market_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    // assignment_withdrawals enforces a resolution time exactly for
    // non-pending rows. Select the matching cursor and range once per page.
    macro_rules! range {
        ($column:literal, $predicate:literal) => {
            concat!(
                "select id::text,claim_id::text,job_id::text,title,display_name,status,
                created_at::text,resolved_at::text,claim_status,own,invoiced,emergency
                from private.release_items_v2 w where ",
                $predicate,
                " and ($1::text is null or ",
                $column,
                "<$1::text::timestamptz or (",
                $column,
                "=$1::text::timestamptz and w.id>$2::text::uuid))
                order by ",
                $column,
                " desc,w.id limit 201"
            )
        };
    }
    let sql = if p.p_history {
        range!("w.resolved_at", "w.status<>'pending'")
    } else {
        range!("w.created_at", "w.status='pending'")
    };
    let rows = sqlx::query(sql)
        .bind(at)
        .bind(key)
        .fetch_all(&mut *db)
        .await?;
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
    let rows=sqlx::query("select claim_id::text,job_id::text,title,display_name,removal_reason,reason,created_at::text,decision,decision_reason from private.appeal_history h
 where (decision is null)=$1 and ($2::text is null or (h.created_at,h.claim_id)<($2::text::timestamptz,$3::text::uuid)) order by h.created_at desc,h.claim_id desc limit 30")
 .bind(p.p_pending).bind(at).bind(key).fetch_all(db).await?;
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
    sqlx::query("select set_config('luminovia.appeal_id',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    sqlx::query_scalar("select lecturer_id::text from private.appeal_write_claims for update")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(in crate::invoice_repository::jobs) async fn submit(
    db: &mut PgConnection,
    p: Submit,
) -> Result<Value> {
    let key = id(&p.p_claim_id)?;
    let why = reason(&p.p_reason, 5)?;
    let owner = lock(db, &key, Scope::Teacher).await?;
    let events=bounded(sqlx::query("select id::text,actor_id::text,reason from private.appeal_events e order by e.created_at desc,e.id desc limit 50001").fetch_all(&mut *db).await?)?;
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
    if let Some((old, note)) = sqlx::query_as::<_, (String, String)>(
        "select removal_event_id::text,reason from private.appeal_write_own",
    )
    .fetch_optional(&mut *db)
    .await?
    {
        return if old == removal && note == why {
            Ok(Value::Null)
        } else {
            Err(STALE)
        };
    }
    sqlx::query("insert into private.appeal_write_own(claim_id,removal_event_id,reason) values($1::text::uuid,$2::text::uuid,$3)").bind(&key).bind(removal).bind(why).execute(&mut *db).await?;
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
    let row=sqlx::query("select decision,decision_reason,reviewed_by=auth.uid() from private.appeal_write_review for update").fetch_optional(&mut *db).await?.ok_or(BAD)?;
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
    let changed=sqlx::query("update private.appeal_write_review set decision=$1,decision_reason=$2,reviewed_at=$3::text::timestamptz,reviewed_by=auth.uid() where decision is null").bind(p.p_approve).bind(why).bind(&reviewed).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    sqlx::query(crate::admin_activity::APPEAL_WRITE_AUDIT)
        .bind(&key)
        .bind(json!({"approved":p.p_approve}).to_string())
        .execute(&mut *db)
        .await?;
    if sqlx::query("update private.appeal_write_notifications set read_at=null,created_at=$3::text::timestamptz where kind='claim_cancelled' and user_id=$1::text::uuid and resource_id=$2::text::uuid").bind(&owner).bind(&key).bind(&reviewed).execute(&mut *db).await?.rows_affected()==0{
  crate::invoice_repository::notification_create::Notice::AppealDecision{user:&owner}.insert(db,&key).await?;
 }
    Ok(Value::Null)
}
