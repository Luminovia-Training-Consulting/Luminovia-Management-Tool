use super::*;
mod dao;
type History = BTreeMap<String, Vec<Value>>;
async fn bookings(
    db: &mut PgConnection,
    key: &str,
    now: Timestamp,
    manager: bool,
) -> Result<Vec<Value>> {
    let rows = bounded(dao::bookings(db, key).await?)?;
    if rows.is_empty() {
        return Ok(vec![]);
    }
    let mut sessions = History::new();
    let mut events = History::new();
    let mut starts = BTreeMap::new();
    for r in bounded(dao::sessions(db, key).await?)? {
        let id = text(&r, "claim_id")?;
        let raw = text(&r, "starts_at")?;
        starts.entry(id.to_owned()).or_insert(stamp(raw)?);
        sessions.entry(id.into()).or_default().push(
            json!({"starts_at":instant(raw)?,"ends_at":instant(text(&r,"ends_at")?)?,
 "released_at":optional(&r,"released_at")?.map(instant).transpose()?}),
        )
    }
    for r in bounded(dao::events(db, key).await?)? {
        events.entry(text(&r,"claim_id")?.into()).or_default().push(json!({"type":text(&r,"event_type")?,"created_at":instant(text(&r,"created_at")?)?,"reason":optional(&r,"reason")?}))
    }
    rows.iter().map(|r|{
 let id=text(r,"id")?;
 let state=text(r,"status")?;
 let can_cancel = state == "confirmed"
     && !flag(r, "invoiced")?
     && if manager {
         starts.contains_key(id)
     } else {
         starts.get(id).is_some_and(|t| *t > now)
     };
 Ok(json!({"id":id,"lecturer_id":text(r,"lecturer_id")?,"lecturer_name":text(r,"display_name")?,"status":state,
 "created_at":instant(text(r,"created_at")?)?,"can_cancel":can_cancel,
 "sessions":sessions.remove(id).unwrap_or_default(),"events":events.remove(id).unwrap_or_default()}))
 }).collect()
}
async fn budgets(
    db: &mut PgConnection,
    key: &str,
    s: &PgRow,
    capacity: i32,
) -> Result<(Value, Value)> {
    if !flag(s, "visible")? {
        return Ok((Value::Null, Value::Null));
    }
    let price = dao::price(db, key).await?;
    let budget = |raw: &str| money(i128::from(cents(raw)?) * i128::from(capacity));
    let gross = if flag(s, "gross")? {
        optional(&price, "gross_total_amount")?
            .map(budget)
            .transpose()?
            .unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    let net = if optional(&price, "pricing_mode")? == Some("role_split") {
        gross.clone()
    } else {
        budget(text(&price, "total_amount")?)?
    };
    Ok((gross, net))
}
pub(in crate::invoice_repository::jobs) async fn lifecycle(
    db: &mut PgConnection,
    p: Job,
) -> Result<Value> {
    let key = id(&p.p_job_id)?;
    let s = scope(db, &key).await?;
    let now = Timestamp::now();
    let rights = rights::load(db, &key, &s).await?;
    let manager = flag(&s, "manager")?;
    let company = flag(&s, "company")?;
    let assigned = flag(&s, "teacher")? && flag(&s, "assigned")?;
    let capacity = s.try_get::<i32, _>("capacity")?;
    let status = text(&s, "status")?;
    let accepted = bounded(dao::capacity(db, &key).await?)?;
    let confirmed = accepted.len() as i32;
    let mut replaceable = vec![];
    if manager && accepted.len() == 1 {
        let id = &accepted[0];
        let row = dao::handover(db, id).await?;
        if (!flag(&row, "block")? || flag(&row, "courses")? && flag(&row, "staff")?)
            && release::handover::replaceable(db, id, &row).await?
        {
            replaceable.push(id)
        }
    }
    let org = optional(&s, "organisation_id")?;
    let attached = dao::attached(db, &key).await?;
    let column = |name: &str| {
        attached
            .as_ref()
            .map(|r| optional(r, name))
            .transpose()
            .map(Option::flatten)
    };
    let contact = if (manager || company || assigned && flag(&s, "released")?)
        && (!(manager || assigned) || !briefing::custom(db, &key).await?)
    {
        contact(db, &key, &s, org, false).await?
    } else {
        Value::Null
    };
    let (gross, net) = budgets(db, &key, &s, capacity).await?;
    let claims = bookings(db, &key, now, manager).await?;
    Ok(
        json!({"class_id":column("class_id")?,"class_name":column("class_name")?,"meeting_url":column("meeting_url")?,"dispatch_contact":contact,
 "can_edit_dispatch":editable(&s)?&&flag(&s,"active")?,"version":s.try_get::<i32,_>("lifecycle_version")?,"capacity":capacity,
 "capacity_basis":text(&s,"capacity_basis")?,"confirmed_count":confirmed,"open_positions":if status=="published"{capacity-confirmed}else{0},
 "can_set_capacity":false,"gross_budget":gross,"max_net_budget":net,"can_manage":manager,"can_edit_metadata":manager&&status!="archived",
 "replaceable_claim_ids":replaceable,"organisation_id":if manager||company{org}else{None},"can_reassign_company":rights.company,"can_edit":rights.edit,
 "can_assign_unpublished":manager&&status=="draft"&&optional(&s,"course_run_id")?.is_some(),"can_edit_course_details":rights.details,
 "can_edit_schedule":rights.schedule,"can_duplicate":rights.duplicate,"claims":claims}),
    )
}
