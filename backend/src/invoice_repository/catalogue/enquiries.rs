use super::*;
use crate::invoice_repository::{
    period::{Cursor, bounded, stamp},
    records::instant,
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    p_enquiry_id: String,
}
fn limit() -> i64 {
    40
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_status: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "limit")]
    p_limit: i64,
}
async fn allowed(db: &mut PgConnection, write: bool) -> Result<bool> {
    let r = actor(db, None, write, false).await?;
    if !flag(&r, "companies")? {
        return Err(DENIED);
    }
    flag(&r, "courses")
}
fn optional<'a>(r: &'a PgRow, k: &str) -> Result<Option<&'a str>> {
    Ok(r.try_get(k)?)
}
async fn choices(db: &mut PgConnection, sql: &'static str) -> Result<Vec<Value>> {
    Ok(bounded(
        sqlx::query_as::<_, (String, String)>(sql)
            .fetch_all(db)
            .await?,
    )?
    .into_iter()
    .map(|(id, label)| json!({"id":id,"label":label}))
    .collect())
}
pub(super) async fn options(db: &mut PgConnection, _: account::Empty) -> Result<Value> {
    let convert = allowed(db, false).await?;
    let companies = choices(
        db,
        "select id::text,label from private.intake_clients order by label,id limit 50001",
    )
    .await?;
    let templates = if convert {
        choices(
            db,
            "select id::text,label from private.intake_templates order by label,id limit 50001",
        )
        .await?
    } else {
        vec![]
    };
    let staff = choices(
        db,
        "select id::text,label from private.intake_staff order by label,id limit 50001",
    )
    .await?;
    Ok(json!({"organisations":companies,"templates":templates,"staff":staff,"can_convert":convert}))
}
pub(super) async fn inbox(db: &mut PgConnection, p: Page) -> Result<Value> {
    let status = p.p_status;
    if p.p_search.chars().count() > 200
        || p.p_search.contains('\0')
        || !matches!(
            status.as_str(),
            "" | "received" | "reviewing" | "awaiting_customer" | "converted" | "closed"
        )
    {
        return Err(BAD);
    }
    let mut c = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    allowed(db, false).await?;
    let search = p.p_search.trim().to_lowercase();
    let batch = if search.is_empty() { c.limit + 1 } else { 256 };
    let mut items = Vec::new();
    while items.len() <= c.limit as usize {
        let rows=sqlx::query("select e.id::text,e.payload->>'company_name' company_name,e.payload->>'topic' topic,e.payload->>'email' email,
 e.status,e.version,e.received_at::text,e.updated_at::text,e.responsible_name from private.intake_records e
 where ($1='' or e.status=$1) and ($2::text is null or (e.updated_at,e.id)<($2::text::timestamptz,$3::text::uuid)) order by e.updated_at desc,e.id desc limit $4")
 .bind(&status).bind(&c.at).bind(&c.key).bind(batch).fetch_all(&mut *db).await?;
        for r in &rows {
            let name = text(r, "company_name")?;
            let topic = text(r, "topic")?;
            if !search.is_empty()
                && !format!("{name} {topic} {}", text(r, "email")?)
                    .to_lowercase()
                    .contains(&search)
            {
                continue;
            }
            items.push(json!({"id":text(r,"id")?,"company_name":name,"topic":topic,"status":text(r,"status")?,"version":r.try_get::<i32,_>("version")?,
 "received_at":instant(text(r,"received_at")?)?,"updated_at":instant(text(r,"updated_at")?)?,"responsible_name":optional(r,"responsible_name")?}));
            if items.len() > c.limit as usize {
                break;
            }
        }
        if rows.len() < batch as usize {
            break;
        }
        let last = rows.last().ok_or(INVALID)?;
        c.at = Some(instant(text(last, "updated_at")?)?);
        c.key = Some(text(last, "id")?.into());
    }
    let more = items.len() > c.limit as usize;
    items.truncate(c.limit as usize);
    let cursor = if more {
        items
            .last()
            .map(|r| json!({"at":r["updated_at"],"id":r["id"]}))
    } else {
        None
    };
    Ok(json!({"items":items,"has_more":more,"next_cursor":cursor}))
}
async fn detachable(db: &mut PgConnection, run: &str, org: &str) -> Result<bool> {
    // One scoped snapshot for both the detail page and the locked command.
    // Independent facts avoid multiplying sessions by jobs and enrolments.
    let mut course = false;
    let mut blocked = false;
    let mut earliest = None;
    crate::invoice_repository::period::bounded_rows(
        db,
        sqlx::query(crate::invoice_repository::amendments::INTAKE_DETACHMENT)
            .bind(run)
            .bind(org),
        |row| {
            match text(&row, "kind")? {
                "course" => course = !flag(&row, "published")?,
                "session" => {
                    if let Some(raw) = optional(&row, "starts_at")? {
                        let time = stamp(raw)?;
                        earliest = Some(earliest.map_or(time, |old: Timestamp| old.min(time)));
                    }
                }
                "job" => blocked |= !matches!(text(&row, "status")?, "draft" | "archived"),
                _ => blocked = true,
            }
            Ok(())
        },
    )
    .await?;
    Ok(course && !blocked && earliest.is_none_or(|t| t > Timestamp::now()))
}
pub(super) async fn detail(db: &mut PgConnection, p: Key) -> Result<Value> {
    let can_convert = allowed(db, false).await?;
    let key = id(&p.p_enquiry_id)?;
    let r=sqlx::query("select payload::text,status,responsible_id::text,organisation_id::text,course_run_id::text,version,received_at::text,updated_at::text from private.intake_records where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let run = optional(&r, "course_run_id")?;
    let org = optional(&r, "organisation_id")?;
    let status = text(&r, "status")?;
    let detach = if let (Some(k), Some(company)) = (run, org)
        && can_convert
        && status == "converted"
    {
        detachable(db, k, company).await?
    } else {
        false
    };
    let history=bounded(sqlx::query("select h.id::text,action,reason,actor_name,h.created_at::text from private.intake_history h where enquiry_id=$1::text::uuid order by h.created_at,h.id limit 50001")
 .bind(&key).fetch_all(db).await?)?.iter().map(|r|Ok(json!({"id":text(r,"id")?,"action":text(r,"action")?,"reason":text(r,"reason")?,"actor_name":optional(r,"actor_name")?,"created_at":instant(text(r,"created_at")?)?}))).collect::<Result<Vec<_>>>()?;
    Ok(
        json!({"id":key,"payload":serde_json::from_str::<Value>(text(&r,"payload")?).map_err(|_|INVALID)?,"status":status,
 "responsible_id":optional(&r,"responsible_id")?,"organisation_id":org,"course_run_id":run,"can_unlink_course":detach,
 "version":r.try_get::<i32,_>("version")?,"received_at":instant(text(&r,"received_at")?)?,"updated_at":instant(text(&r,"updated_at")?)?,"history":history}),
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    pub(super) p_enquiry_id: String,
    pub(super) p_action: String,
    pub(super) p_payload: Value,
    pub(super) p_expected_version: i32,
    pub(super) p_request_id: String,
}
pub(super) async fn lock(db: &mut PgConnection, key: &str, exclusive: bool) -> Result<PgRow> {
    sqlx::query("select set_config('luminovia.enquiry_id',$1,true)")
        .bind(key)
        .execute(&mut *db)
        .await?;
    let sql = if exclusive {
        "select payload::text,status,version,responsible_id::text,organisation_id::text,course_run_id::text from private.intake_write_rows for update"
    } else {
        "select payload::text,status,version,responsible_id::text,organisation_id::text,course_run_id::text from private.intake_write_rows for share"
    };
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)
}
pub(super) async fn active_client(db: &mut PgConnection, org: &str) -> Result<()> {
    sqlx::query("select id from private.intake_write_clients where id=$1::text::uuid for share")
        .bind(org)
        .fetch_optional(db)
        .await?
        .ok_or(BAD)?;
    Ok(())
}
async fn convert(db: &mut PgConnection, org: &str, source: &Value, v: &Value) -> Result<String> {
    use crate::invoice_repository::editor::create_record;
    fields(
        v,
        &[
            "template_id",
            "sessions",
            "time_zone",
            "delivery_type",
            "venue",
            "teaching_language",
            "draft",
            "exam_required",
        ],
    )?;
    active_client(db, org).await?;
    if !matches!(v["delivery_type"].as_str(), Some("online" | "onsite")) {
        return Err(BAD);
    }
    let template = if let Some(key) = optional_id(v, "template_id")? {
        if v.get("draft").is_some() {
            return Err(BAD);
        }
        sqlx::query(
            "select id from private.intake_write_templates where id=$1::text::uuid for share",
        )
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
        key
    } else {
        let mut draft = if let Some(values) = v.get("draft") {
            fields(
                values,
                &[
                    "title",
                    "description",
                    "syllabus",
                    "prerequisites",
                    "topic_ids",
                    "exam_required",
                ],
            )?;
            if !values["description"].is_string() {
                return Err(BAD);
            }
            values.clone()
        } else {
            json!({"title":source["topic"],"description":source["message"]})
        };
        draft["owner_organisation_id"] = json!(org);
        create_record(db, true, draft).await?
    };
    let mut values = v.clone();
    values.as_object_mut().ok_or(BAD)?.remove("draft");
    values["template_id"] = json!(template);
    values["organisation_id"] = json!(org);
    create_record(db, false, values).await
}
fn explanation<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    let reason = string(v, k, 4096)?.trim();
    if !(1..=4000).contains(&reason.chars().count()) {
        return Err(BAD);
    }
    Ok(reason)
}
pub(super) async fn manage(db: &mut PgConnection, args: Command) -> Result<Value> {
    let key = id(&args.p_enquiry_id)?;
    let req = id(&args.p_request_id)?;
    let action = args.p_action.as_str();
    let payload = &args.p_payload;
    let version = args.p_expected_version;
    allowed(db, true).await?;
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('enquiry-actor:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    let r = lock(db, &key, true).await?;
    if !allowed(db, false).await? && matches!(action, "convert" | "unlink_course") {
        return Err(DENIED);
    }
    let signature = json!({"id":key,"action":action,"version":version,"payload":payload});
    if let Some(saved) = sqlx::query_scalar::<_, String>(
        "select signature::text from private.intake_write_receipts where request_id=$1::text::uuid",
    )
    .bind(&req)
    .fetch_optional(&mut *db)
    .await?
    {
        if serde_json::from_str::<Value>(&saved).map_err(|_| INVALID)? != signature {
            return Err(BAD);
        }
        return Ok(json!(key));
    }
    if r.try_get::<i32, _>("version")? != version {
        return Err(STALE);
    }
    let next = version.checked_add(1).ok_or(STALE)?;
    let source: Value = serde_json::from_str(text(&r, "payload")?).map_err(|_| INVALID)?;
    let mut status = text(&r, "status")?;
    let mut org = optional(&r, "organisation_id")?.map(str::to_owned);
    let mut run = optional(&r, "course_run_id")?.map(str::to_owned);
    let mut assignee = optional(&r, "responsible_id")?.map(str::to_owned);
    let mut reason = "";
    match action {
        "status" => {
            fields(payload, &["status", "reason"])?;
            reason = explanation(payload, "reason")?;
            let dest = string(payload, "status", 50)?;
            match (status, dest) {
                ("received" | "awaiting_customer", "reviewing" | "closed")
                | ("reviewing", "awaiting_customer" | "closed")
                | ("closed", "reviewing") => status = dest,
                _ => return Err(BAD),
            }
        }
        "note" => {
            fields(payload, &["note"])?;
            reason = explanation(payload, "note")?;
        }
        "assign" => {
            fields(payload, &["user_id"])?;
            assignee = optional_id(payload, "user_id")?;
            if let Some(k) = &assignee {
                sqlx::query("select id from private.intake_staff where id=$1::text::uuid")
                    .bind(k)
                    .fetch_optional(&mut *db)
                    .await?
                    .ok_or(BAD)?;
            }
        }
        "link_customer" if run.is_none() => {
            fields(payload, &["organisation_id"])?;
            let target = optional_id(payload, "organisation_id")?.ok_or(BAD)?;
            active_client(db, &target).await?;
            org = Some(target);
        }
        "create_customer" if org.is_none() && run.is_none() => {
            fields(payload, &[])?;
            let target = crate::invoice_repository::request_keys::fresh()?;
            context(db, &target).await?;
            company::store(
                db,
                &target,
                &json!({"name":source["company_name"],"time_zone":source["time_zone"]}),
                true,
            )
            .await?;
            company::save_contact(db,&target,None,&json!({"name":source["contact_name"],"email":source["email"],"phone":source["phone"]})).await?;
            org = Some(target);
        }
        "unlink_course" => {
            fields(payload, &["run_id", "reason"])?;
            reason = explanation(payload, "reason")?;
            let target = optional_id(payload, "run_id")?.ok_or(BAD)?;
            if status != "converted" || run.as_ref() != Some(&target) {
                return Err(STALE);
            }
            sqlx::query("select id from private.intake_write_jobs order by id for share")
                .fetch_all(&mut *db)
                .await?;
            sqlx::query("select id from private.intake_write_courses for update")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(STALE)?;
            if !allowed(db, false).await? {
                return Err(DENIED);
            }
            if !detachable(db, &target, org.as_deref().ok_or(STALE)?).await? {
                return Err(STALE);
            }
            run = None;
            status = "reviewing";
        }
        "convert"
            if run.is_none()
                && matches!(status, "received" | "reviewing" | "awaiting_customer") =>
        {
            run = Some(convert(db, org.as_deref().ok_or(BAD)?, &source, payload).await?);
            status = "converted";
        }
        _ => return Err(BAD),
    }
    sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_INTAKE_WRITE_ROWS)
        .bind(status)
        .bind(assignee)
        .bind(org)
        .bind(run)
        .bind(next)
        .bind(utc(Timestamp::now()))
        .bind(version)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(STALE)?;
    sqlx::query("insert into private.intake_write_receipts(actor_id,request_id,signature,enquiry_id) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid)")
 .bind(req).bind(signature.to_string()).bind(&key).execute(&mut *db).await?;
    sqlx::query("insert into private.intake_write_events(enquiry_id,actor_id,action,reason) values($1::text::uuid,auth.uid(),$2,$3)").bind(&key).bind(action).bind(reason).execute(&mut *db).await?;
    sqlx::query(crate::admin_activity::INTAKE_WRITE_AUDIT)
        .bind(format!("enquiry.{action}"))
        .bind(&key)
        .execute(db)
        .await?;
    Ok(json!(key))
}
