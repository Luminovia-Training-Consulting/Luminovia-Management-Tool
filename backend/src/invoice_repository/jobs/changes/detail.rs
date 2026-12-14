use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Detail {
    p_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::invoice_repository::jobs) struct Link {
    p_job_id: Option<String>,
    p_claim_id: Option<String>,
}
pub(in crate::invoice_repository::jobs) async fn candidates(
    db: &mut PgConnection,
    _: Empty,
) -> Result<Value> {
    eligible(db, None, None).await
}
pub(in crate::invoice_repository::jobs) async fn linked(
    db: &mut PgConnection,
    p: Link,
) -> Result<Value> {
    if p.p_job_id.is_none() && p.p_claim_id.is_none() {
        return Ok(json!([]));
    }
    eligible(
        db,
        p.p_job_id.as_deref().map(id).transpose()?,
        p.p_claim_id.as_deref().map(id).transpose()?,
    )
    .await
}
async fn eligible(
    db: &mut PgConnection,
    job: Option<String>,
    claim: Option<String>,
) -> Result<Value> {
    let actor = Actor::load(db).await?;
    let mut out = vec![];
    let mut at = None::<String>;
    let mut cursor = None::<String>;
    while out.len() < 250 {
        let rows=sqlx::query("select c.id::text,c.created_at::text,c.course_run_id::text from private.change_claims c where c.status='confirmed'
 and ($1::text is null or c.job_id=$1::text::uuid) and ($2::text is null or c.id=$2::text::uuid)
 and ($3::text is null or c.created_at<$3::text::timestamptz or (c.created_at=$3::text::timestamptz and c.id>$4::text::uuid))
 and exists(select from private.change_allocations s where s.claim_id=c.id)
 order by c.created_at desc,c.id limit 250").bind(&job).bind(&claim).bind(at).bind(cursor).fetch_all(&mut *db).await?;
        let Some(last) = rows.last() else { break };
        at = Some(text(last, "created_at")?.to_owned());
        cursor = Some(text(last, "id")?.to_owned());
        let keys = rows
            .iter()
            .map(|r| Ok(text(r, "id")?.to_owned()))
            .collect::<Result<Vec<_>>>()?;
        let mut ids = BTreeSet::new();
        for r in &rows {
            if let Some(run) = optional(r, "course_run_id")? {
                ids.insert(run.to_owned());
            }
        }
        let courses = schedule::load(db, ids.into_iter().collect()).await?;
        let sources = source::load(db, &keys).await?;
        for key in keys {
            let s = sources.get(&key).ok_or(STALE)?;
            let r = &s.row;
            let course = optional(r, "course_run_id")?.and_then(|id| courses.get(id));
            let group = course.is_some_and(schedule::Course::group);
            let shared = course.is_some_and(schedule::Course::shared);
            if (!s.clean && (s.staff || !s.eligible))
                || (!group && (r.try_get::<i32, _>("capacity")? != 1 || !s.future()?))
                || group && ((!actor.manager && s.staff) || !shared)
            {
                continue;
            }
            let direct = s.correction(&actor, group)?;
            let single = s.editable(course)?;
            let mut item = json!({"claim_id":key,"title":text(r,"title")?,"time_zone":text(r,"time_zone")?,"lecturer_name":text(r,"display_name")?,
 "customer_view":!s.staff,"commissioned":s.commissioned,"company_change_editable":!s.staff&&s.eligible,
 "can_price":s.staff&&(s.snapshot["lecturer_id"]==actor.id||s.authority(&actor)),
 "company_source_version":if s.staff{Value::Null}else{s.snapshot["job_version"].clone()},
 "customer_price":s.gross()?,"current":s.view(&actor,&s.snapshot),"schedule_editable":single||shared,
 "shared_schedule_only":shared,"shared_commercial_editable":actor.manager&&shared&&s.future()?&&!flag(r,"evidence")?,
 "can_direct_fee_correct":direct&&s.authority(&actor),"can_direct_schedule_correct":direct&&single});
            if actor.correction && s.price(&actor) {
                item["retirement_candidates"] = json!(s.retirements(&actor, course)?);
            }
            out.push(item);
            if out.len() == 250 {
                break;
            }
        }
        if rows.len() < 250 {
            break;
        }
    }
    Ok(Value::Array(out))
}
fn json_value(r: &PgRow, key: &str) -> Result<Value> {
    optional(r, key)?
        .map(|s| serde_json::from_str(s).map_err(|_| INVALID))
        .transpose()
        .map(|v| v.unwrap_or_default())
}
fn without(v: &Value, keys: &[&str]) -> Value {
    let mut value = v.clone();
    if let Some(fields) = value.as_object_mut() {
        for k in [
            "session_evidence",
            "offer_sessions",
            "job_version",
            "claim_status",
            "amendment_version",
            "readiness",
        ]
        .iter()
        .chain(keys)
        {
            fields.remove(*k);
        }
    }
    value
}
pub(super) fn direct_only(
    old: &Value,
    new: &Value,
    fee: bool,
    schedule: bool,
    money: bool,
) -> Result<bool> {
    if new.get("retire_session_id").is_some()
        || schedule && new.get("direct_schedule_correction").is_some()
    {
        return Ok(true);
    }
    let price = [
        "amount",
        "total_amount",
        "rate_unit",
        "direct_fee_correction",
    ];
    if new["direct_fee_correction"] == true
        && fee
        && money
        && without(old, &price) == without(new, &price)
    {
        return Ok(true);
    }
    Ok(schedule
        && old["sessions"] != new["sessions"]
        && without(old, &["sessions"]) == without(new, &["sessions"])
        && amounts::total(old, &new["sessions"])? == amounts::amount(&old["total_amount"])?)
}
pub(super) fn project(
    r: &PgRow,
    ctx: &Context,
    s: &Source,
    a: &Actor,
    events: Vec<Value>,
) -> Result<Value> {
    let old = json_value(r, "original")?;
    let new = json_value(r, "proposed")?;
    let money = amounts::changed(&old, &new)?;
    let course = optional(r, "run_id")?.and_then(|k| ctx.courses.get(k));
    let progress = optional(r, "group_id")?
        .map(|k| ctx.groups.get(k).ok_or(STALE))
        .transpose()?;
    let grouped = course.is_some_and(schedule::Course::group);
    let shared = course.is_some_and(schedule::Course::shared);
    let status = text(r, "status")?;
    let own = text(r, "requester_id")? == a.id;
    let teacher = text(r, "lecturer_id")? == a.id;
    let draft = status == "draft" && own;
    let review = flag(r, "review")?;
    let pending = flag(r, "requires_coordination")? && progress.is_none();
    let coordinate = pending && status == "submitted";
    let authority = s.authority(a);
    let funds = !money || authority;
    let direct = s.correction(a, grouped)?;
    let single = s.editable(course)?;
    let fee = direct && authority;
    let schedule = direct && single;
    let can_correct =
        if !draft || !s.staff || flag(r, "requested_by_customer")? || progress.is_some() {
            false
        } else if flag(r, "staff_direct")? {
            let commission = s.commissioned
                && a.management
                && a.finance
                && s.free
                && s.eligible
                && !grouped
                && !flag(&s.row, "company_internal")?;
            a.reviewer
                && flag(r, "manager_self")?
                && !teacher
                && !flag(r, "lecturer_approved")?
                && (funds || commission)
        } else {
            a.correction && !grouped && funds && direct_only(&old, &new, fee, schedule, money)?
        };
    let mut v = json!({"id":text(r,"id")?,"claim_id":text(r,"claim_id")?,"requester_id":text(r,"requester_id")?,"lecturer_id":text(r,"lecturer_id")?,
 "status":status,"version":r.try_get::<i32,_>("version")?,"reason":text(r,"reason")?,
 "schedule_editable":single||shared,"shared_schedule_only":progress.is_some()||shared,"shared_schedule":progress.map(Group::view),
 "customer_view":!s.staff,"requested_by_customer":flag(r,"requested_by_customer")?,"commissioned":s.commissioned,
 "awaits_location_disclosure":teacher&&s.staff&&old["location"]!=new["location"]&&!s.disclosed,
 "original":s.view(a,&old),"proposed":s.view(a,&new),"can_price":s.staff&&(teacher||authority),
 "awaiting_coordination":coordinate,"can_coordinate":coordinate&&a.manager,
 "shared_commercial_editable":s.staff&&a.manager&&grouped&&!flag(&s.row,"evidence")?&&old["sessions"][0]["starts_at"].as_str().and_then(|s|s.parse::<Timestamp>().ok()).is_some_and(|t|t>Timestamp::now()),
 "can_edit":draft,"can_submit":draft&&new.get("direct_fee_correction").is_none()&&new.get("direct_schedule_correction").is_none(),
 "can_respond":!review&&s.staff&&!pending&&matches!(status,"submitted"|"awaiting_response")&&progress.is_none_or(|g|g.status()!="blocked")&&(teacher||a.manager&&funds),
 "can_apply":s.staff&&status=="accepted"&&progress.is_none_or(|g|g.status()=="ready"&&(!g.needs_finance||a.finance)&&(!g.needs_gross||a.gross))&&a.manager&&funds,
 "can_withdraw":!review&&own&&matches!(status,"draft"|"submitted"|"awaiting_response"|"accepted"),
 "can_apply_direct_correction":can_correct,"can_direct_fee_correct":draft&&fee,"can_direct_schedule_correct":draft&&schedule,
 "direct_fee_correction":s.staff&&new.get("direct_fee_correction").is_some(),"direct_schedule_correction":s.staff&&new.get("direct_schedule_correction").is_some(),
 "manager_approved":flag(r,"manager_approved")?,"lecturer_approved":flag(r,"lecturer_approved")?,"applied_as_correction":flag(r,"corrected")?,
 "retire_session_id":null,"retired_session":null,"events":events});
    for k in ["created_at", "updated_at", "applied_at"] {
        v[k] = json!(optional(r, k)?.map(instant).transpose()?);
    }
    if s.staff
        && let Some(retired) = new["retire_session_id"].as_str()
    {
        v["retire_session_id"] = json!(retired);
        if let Some(item) = old["session_evidence"]
            .as_array()
            .and_then(|arr| arr.iter().find(|x| x["id"] == retired))
        {
            v["retired_session"] = json!({"session_id":retired,"starts_at":item["starts_at"],"ends_at":item["ends_at"]});
        }
    }
    if review {
        v["review_mode"] = json!("management");
        v["can_review"] = json!(status == "submitted" && a.reviewer);
        v["can_approve"] = json!(
            status == "submitted"
                && a.reviewer
                && json_value(r, "company_review_patch")?
                    .get("gross_amount")
                    .is_none()
        );
        v["customer_price"] = if !s.staff || a.gross {
            json_value(r, "company_review_price")?
        } else {
            Value::Null
        };
    }
    if draft && a.correction && s.price(a) {
        v["retirement_candidates"] = json!(s.retirements(a, course)?);
    }
    Ok(v)
}
pub(in crate::invoice_repository::jobs) async fn details(
    db: &mut PgConnection,
    p: Detail,
) -> Result<Value> {
    let target = p.p_id.as_deref().map(id).transpose()?;
    list(db, target, None).await
}

pub(in crate::invoice_repository) async fn desk(
    db: &mut PgConnection,
    history: bool,
) -> Result<Value> {
    list(db, None, Some(history)).await
}

async fn list(
    db: &mut PgConnection,
    target: Option<String>,
    history: Option<bool>,
) -> Result<Value> {
    let actor = Actor::load(db).await?;
    let rows=sqlx::query("select v.id::text,claim_id::text,status::text,created_at::text,reason,requires_coordination,group_id::text,review,
 run_id,original::text,proposed::text,version,requester_id::text,lecturer_id::text,staff_direct,company_review_price::text,company_review_patch::text,
 manager_approved_by is not distinct from auth.uid() manager_self,manager_approved_at is not null manager_approved,
 lecturer_approved_at is not null lecturer_approved,updated_at::text,applied_at::text,requested_by_customer,corrected
  ,(select x.lecturer_name from private.change_visible x where x.id=v.id) lecturer_name
 from private.change_details v where ($1::text is null or v.id=$1::text::uuid)
 and ($2::boolean is null or (status in ('applied','rejected','withdrawn'))=$2)
 order by v.created_at desc,v.id limit 250").bind(&target).bind(history).fetch_all(&mut *db).await?;
    if rows.is_empty() {
        return if target.is_some() {
            Err(DENIED)
        } else {
            Ok(json!([]))
        };
    }
    let ctx = Context::load(db, &rows).await?;
    let keys = |k: &str| {
        rows.iter()
            .map(|r| Ok(text(r, k)?.to_owned()))
            .collect::<Result<Vec<_>>>()
    };
    let sources = source::load(db, &keys("claim_id")?).await?;
    let mut events = HashMap::<String, Vec<PgRow>>::new();
    for e in bounded(sqlx::query("select change_id::text,action,created_at::text,actor_id::text,note,display_name from private.change_events e where change_id=any($1::text[]::uuid[]) order by e.created_at,e.id limit 50001").bind(keys("id")?).fetch_all(&mut *db).await?)?{
 events.entry(text(&e,"change_id")?.to_owned()).or_default().push(e);
 }
    let desk = history.is_some();
    let mut items = Vec::new();
    for r in rows {
        let source = sources.get(text(&r, "claim_id")?).ok_or(STALE)?;
        let mut history = Vec::new();
        for e in events.remove(text(&r, "id")?).unwrap_or_default() {
            let note = if flag(&r, "review")? || source.staff || text(&e, "actor_id")? == actor.id {
                text(&e, "note")?
            } else {
                ""
            };
            history.push(json!({"action":text(&e,"action")?,"actor_name":text(&e,"display_name")?,"note":note,"created_at":instant(text(&e,"created_at")?)?}));
        }
        let mut item = project(&r, &ctx, source, &actor, history)?;
        if desk {
            item["lecturer_name"] =
                if item["shared_schedule_only"] == true && item["customer_view"] == false {
                    json!(optional(&r, "lecturer_name")?)
                } else {
                    Value::Null
                };
        }
        items.push(item);
    }
    Ok(Value::Array(items))
}
