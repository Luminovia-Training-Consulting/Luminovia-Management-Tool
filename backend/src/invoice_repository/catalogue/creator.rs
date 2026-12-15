//! Saved course planning. Keep a draft visible before a run has been
//! created. The index carries only its summary, the selected draft its data.
use super::*;
use crate::invoice_repository::records::instant;
use crate::invoice_repository::write_limits::Capacity;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Template {
    p_template_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Copy {
    p_id: String,
    p_title: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selector {
    p_draft_id: Option<String>,
}
pub(super) async fn budget(db: &mut PgConnection, p: Template) -> Result<Value> {
    let row=sqlx::query("select amount::text,currency,rate_unit from private.creator_budget where id=$1::text::uuid")
 .bind(id(&p.p_template_id)?).fetch_optional(db).await?;
    row.as_ref()
        .map(courses::planning_budget)
        .transpose()
        .map(Option::unwrap_or_default)
}
async fn lock_actor(db: &mut PgConnection) -> Result<PgRow> {
    sqlx::query("select singleton from private.exam_lock_installation for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.exam_lock_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.exam_lock_roles order by role for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select manager,internal,enquiries from private.creator_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}
pub(super) async fn copy(db: &mut PgConnection, p: Copy) -> Result<Value> {
    let source = id(&p.p_id)?;
    let title = p.p_title.trim();
    if title.is_empty() || title.contains('\0') || title.chars().count() > 200 {
        return Err(BAD);
    }
    if !flag(&lock_actor(db).await?, "manager")? {
        return Err(DENIED);
    }
    sqlx::query("select id from private.creator_copy_templates where id=$1::text::uuid for share")
        .bind(&source)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let target: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_CREATOR_COPY_TEMPLATES,
    )
    .bind(&source)
    .bind(title)
    .bind(crate::invoice_repository::request_keys::fresh()?)
    .fetch_one(&mut *db)
    .await?;
    let selected: Vec<String> = sqlx::query_scalar("select topic_id::text from private.creator_copy_topics where template_id=$1::text::uuid limit 50001").bind(&source).fetch_all(&mut *db).await?;
    sqlx::query(
        crate::invoice_repository::taxonomy::topics(
            db,
            &selected,
            crate::invoice_repository::taxonomy::sql::CREATOR_COPY,
        )
        .await?,
    )
    .bind(&source)
    .bind(&target)
    .execute(&mut *db)
    .await?;
    sqlx::query(crate::admin_activity::CREATOR_COPY_AUDIT)
        .bind(&target)
        .bind(json!({"source":source}).to_string())
        .execute(db)
        .await?;
    Ok(Value::String(target))
}
fn receipt(r: &PgRow) -> Result<Value> {
    let title = r
        .try_get::<Option<&str>, _>("title")?
        .unwrap_or_default()
        .trim();
    let source = r
        .try_get::<Option<&str>, _>("source_title")?
        .or(r.try_get::<Option<&str>, _>("course_title")?)
        .unwrap_or_default();
    let payload = r
        .try_get::<Option<&str>, _>("data")?
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(|_| INVALID)?;
    Ok(
        json!({"id":text(r,"id")?,"revision":r.try_get::<i32,_>("revision")?,"updated_at":instant(text(r,"updated_at")?)?,
 "title":if title.is_empty(){source}else{title},"from_enquiry":r.try_get::<Option<&str>,_>("enquiry_id")?.is_some(),"state":text(r,"state")?,
 "course_run_id":r.try_get::<Option<&str>,_>("course_run_id")?,"next_action":r.try_get::<Option<&str>,_>("next_action")?,"payload":payload}),
    )
}
macro_rules! receipt_rows {
    ($data:literal,$filter:literal) => {
        concat!(
            "select d.id::text,d.revision,d.updated_at::text,d.state,d.course_run_id::text,
                    d.next_action,d.enquiry_id::text,d.payload#>>'{content,title}' title,
                    d.source_title,d.course_title,",
            $data,
            " as data
             from private.creator_rows d where ",
            $filter
        )
    };
}

// Only an explicit request for an editable draft reads its payload.
// A completed run still has a receipt, even after editing has stopped.
async fn selected(db: &mut PgConnection, key: &str) -> Result<Option<Value>> {
    for query in [
        receipt_rows!(
            "d.payload::text",
            "d.id=$1::text::uuid and d.state='editing'"
        ),
        receipt_rows!(
            "null::text",
            "d.id=$1::text::uuid and d.state not in ('editing','discarded') and d.course_run_id is not null"
        ),
    ] {
        if let Some(row) = sqlx::query(query)
            .bind(key)
            .fetch_optional(&mut *db)
            .await?
        {
            return receipt(&row).map(Some);
        }
    }
    Ok(None)
}

pub(super) async fn list(db: &mut PgConnection, p: Selector) -> Result<Value> {
    sqlx::query("select id from private.creator_actor")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if let Some(key) = p.p_draft_id.as_deref() {
        let item = selected(db, &id(key)?).await?;
        return Ok(Value::Array(item.into_iter().collect()));
    }
    const CAP: usize = 120;
    let mut items = Vec::new();
    for query in [
        receipt_rows!(
            "null::text",
            "d.state='editing' order by d.updated_at desc,d.id limit $1"
        ),
        receipt_rows!(
            "null::text",
            "d.state not in ('editing','discarded') and d.course_run_id is not null
                                     order by d.updated_at desc,d.id limit $1"
        ),
    ] {
        if items.len() == CAP {
            break;
        }
        for row in sqlx::query(query)
            .bind((CAP - items.len()) as i64)
            .fetch_all(&mut *db)
            .await?
        {
            items.push(receipt(&row)?);
        }
    }
    Ok(Value::Array(items))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Command {
    p_action: String,
    p_draft_id: String,
    p_expected_revision: i32,
    p_payload: Value,
}
struct Draft {
    state: String,
    revision: i32,
    payload: Value,
    enquiry: Option<String>,
    version: Option<i32>,
}
async fn load(db: &mut PgConnection, key: &str) -> Result<Option<Draft>> {
    let Some(r)=sqlx::query("select state,revision,payload::text,enquiry_id::text,enquiry_version from private.creator_edit_drafts where id=$1::text::uuid for update")
 .bind(key).fetch_optional(db).await? else{return Ok(None)};
    Ok(Some(Draft {
        state: text(&r, "state")?.to_owned(),
        revision: r.try_get("revision")?,
        payload: serde_json::from_str(text(&r, "payload")?).map_err(|_| INVALID)?,
        enquiry: r.try_get("enquiry_id")?,
        version: r.try_get("enquiry_version")?,
    }))
}
async fn response(db: &mut PgConnection, key: &str) -> Result<Value> {
    selected(db, key).await?.ok_or(DENIED)
}
async fn insert(
    db: &mut PgConnection,
    key: &str,
    payload: &Value,
    source: Option<(&str, i32)>,
) -> Result<Value> {
    if Capacity::CreatorDrafts.full(db).await? {
        return Err(BAD);
    }
    let (enquiry, version) = source.unzip();
    sqlx::query("insert into private.creator_edit_drafts(id,owner_id,payload,enquiry_id,enquiry_version)
 values($1::text::uuid,auth.uid(),$2::text::jsonb,$3::text::uuid,$4) on conflict do nothing returning id")
 .bind(key).bind(payload.to_string()).bind(enquiry).bind(version).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    response(db, key).await
}
async fn start(db: &mut PgConnection, key: &str, v: &Value) -> Result<Value> {
    fields(v, &["enquiry_id", "version"])?;
    let source = optional_id(v, "enquiry_id")?.ok_or(BAD)?;
    let row = enquiries::lock(db, &source, false).await?;
    let org = row
        .try_get::<Option<&str>, _>("organisation_id")?
        .ok_or(DENIED)?;
    if row.try_get::<Option<&str>, _>("course_run_id")?.is_some()
        || !matches!(
            text(&row, "status")?,
            "received" | "reviewing" | "awaiting_customer"
        )
    {
        return Err(DENIED);
    }
    enquiries::active_client(db, org).await?;
    let version = row.try_get::<i32, _>("version")?;
    if v["version"] != version {
        return Err(STALE);
    }
    let mut candidates=sqlx::query("select id::text,updated_at::text from private.creator_edit_drafts where enquiry_id=$1::text::uuid and enquiry_version=$2 and state='editing'")
        .bind(&source).bind(version).fetch(&mut *db);
    let mut old: Option<(jiff::Timestamp, String)> = None;
    while let Some(row) = std::future::poll_fn(|cx| candidates.as_mut().poll_next(cx)).await {
        let row = row?;
        let at = crate::invoice_repository::period::stamp(row.try_get("updated_at")?)?;
        let id: String = row.try_get("id")?;
        if old
            .as_ref()
            .is_none_or(|(best, key)| at > *best || at == *best && id < *key)
        {
            old = Some((at, id));
        }
    }
    drop(candidates);
    if let Some((_, old)) = old {
        return response(db, &old).await;
    }
    let p: Value = serde_json::from_str(text(&row, "payload")?).map_err(|_| INVALID)?;
    let payload = json!({"run":{"template_id":"","organisation_id":org,"time_zone":p["time_zone"],"delivery_type":if p["delivery_type"]=="onsite"{"onsite"}else{"online"},
 "venue":"","archived":false,"sessions":[{"starts_at":"","ends_at":""}]},
 "content":{"title":p["topic"],"description":p["message"],"syllabus":"","prerequisites":"","topic_ids":[],"archived":false}});
    insert(db, key, &payload, Some((&source, version))).await
}
async fn lock_company(db: &mut PgConnection, org: &str, manager: bool) -> Result<()> {
    if !manager {
        sqlx::query("select user_id from private.creator_edit_members where organisation_id=$1::text::uuid for share").bind(org).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    }
    sqlx::query("select id from private.creator_edit_companies where id=$1::text::uuid for share")
        .bind(org)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn template(db: &mut PgConnection, key: &str, owner: Option<&str>) -> Result<()> {
    sqlx::query("select id from private.creator_edit_templates where id=$1::text::uuid and ($2::text is null or owner_organisation_id=$2::text::uuid) for share")
 .bind(key).bind(owner).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn company_scope(
    db: &mut PgConnection,
    key: &str,
    entry: Option<&Draft>,
    action: &str,
    payload: &Value,
) -> Result<()> {
    let org = if let Some(row) = entry {
        let receipt = sqlx::query(
            "select course_organisation::text from private.creator_rows
             where id=$1::text::uuid and state<>'discarded' and (state='editing' or course_run_id is not null)"
        )
            .bind(key)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        if row.state == "created" {
            text(&receipt, "course_organisation")?.to_owned()
        } else {
            optional_id(&row.payload["run"], "organisation_id")?.ok_or(DENIED)?
        }
    } else {
        optional_id(&payload["run"], "organisation_id")?.ok_or(DENIED)?
    };
    lock_company(db, &org, false).await?;
    let run = &payload["run"];
    if action == "save" {
        if run["organisation_id"] != org {
            return Err(DENIED);
        }
        template(
            db,
            &optional_id(run, "template_id")?.ok_or(DENIED)?,
            Some(&org),
        )
        .await?;
    }
    if let Some(row) = entry.filter(|r| r.state == "editing") {
        let old = &row.payload["run"];
        template(
            db,
            &optional_id(old, "template_id")?.ok_or(DENIED)?,
            Some(&org),
        )
        .await?;
        if action == "create_course"
            && (payload["next_action"] != "course"
                || payload.get("content") != Some(&Value::Null)
                || run["organisation_id"] != org
                || run["template_id"] != old["template_id"]
                || run.get("operational_preset").is_some())
        {
            return Err(DENIED);
        }
    }
    Ok(())
}
async fn confirm(
    db: &mut PgConnection,
    key: &str,
    draft: &Draft,
    payload: &Value,
    internal: bool,
) -> Result<String> {
    use crate::invoice_repository::editor::create_record;
    fields(payload, &["run", "content", "next_action"])?;
    let mut run = payload["run"].clone();
    fields(
        &run,
        &[
            "template_id",
            "organisation_id",
            "time_zone",
            "delivery_type",
            "venue",
            "sessions",
            "teaching_language",
            "operational_preset",
            "exam_required",
        ],
    )?;
    let org = optional_id(&run, "organisation_id")?;
    let preset = run.as_object_mut().ok_or(BAD)?.remove("operational_preset");
    let mode = string(&run, "delivery_type", 30)?.to_owned();
    match payload["next_action"].as_str() {
        Some("course") => {}
        Some("offer") if internal && org.is_some() => {
            sqlx::query("select jobs from private.editor_actor where jobs")
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
        _ => return Err(DENIED),
    }
    if !internal && (org.is_none() || preset.is_some()) {
        return Err(DENIED);
    }
    if let Some(k) = &org {
        lock_company(db, k, true).await?
    }
    let selected = optional_id(&run, "template_id")?;
    let created = if let Some(source) = &draft.enquiry {
        if run["organisation_id"] != draft.payload["run"]["organisation_id"] {
            return Err(BAD);
        }
        run.as_object_mut().ok_or(BAD)?.remove("organisation_id");
        if selected.is_none() {
            run["draft"] = payload["content"].clone()
        }
        enquiries::manage(
            db,
            enquiries::Command {
                p_enquiry_id: source.clone(),
                p_action: "convert".into(),
                p_payload: run,
                p_expected_version: draft.version.ok_or(INVALID)?,
                p_request_id: key.to_owned(),
            },
        )
        .await?;
        sqlx::query_scalar::<_,String>("select course_run_id::text from private.intake_write_rows where course_run_id is not null").fetch_optional(&mut *db).await?.ok_or(STALE)?
    } else {
        let selected = if let Some(k) = selected {
            template(db, &k, None).await?;
            k
        } else {
            let mut content = payload["content"].clone();
            fields(
                &content,
                &[
                    "title",
                    "description",
                    "syllabus",
                    "prerequisites",
                    "topic_ids",
                    "exam_required",
                ],
            )?;
            content["owner_organisation_id"] = json!(org);
            create_record(db, true, content).await?
        };
        run["template_id"] = json!(selected);
        run["organisation_id"] = json!(org);
        create_record(db, false, run).await?
    };
    if let Some(p) = preset.filter(|v| !v.is_null()) {
        operational::apply(db, org.as_deref().ok_or(BAD)?, &created, &mode, &p).await?;
    }
    Ok(created)
}
async fn discarded(db: &mut PgConnection, key: &str) -> Result<Value> {
    let row=sqlx::query("select revision,updated_at::text,enquiry_id::text from private.creator_edit_drafts where id=$1::text::uuid and state='discarded'").bind(key).fetch_optional(db).await?.ok_or(STALE)?;
    Ok(
        json!({"id":key,"revision":row.try_get::<i32,_>("revision")?,"updated_at":instant(text(&row,"updated_at")?)?,"state":"discarded",
 "title":"","from_enquiry":row.try_get::<Option<&str>,_>("enquiry_id")?.is_some(),"course_run_id":null,"next_action":null,"payload":null}),
    )
}
pub(super) async fn command(db: &mut PgConnection, p: Command) -> Result<Value> {
    use crate::invoice_repository::canonical::canonical;
    let key = id(&p.p_draft_id)?;
    let action = p.p_action.as_str();
    let payload = &p.p_payload;
    let expected = p.p_expected_revision;
    if !matches!(
        action,
        "start_enquiry" | "save" | "discard" | "duplicate" | "create_course"
    ) || expected < 0
        || !payload.is_object()
        || canonical(payload).len() > 196608
    {
        return Err(BAD);
    }
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('course-creator:'||auth.uid()::text,0))",
    )
    .execute(&mut *db)
    .await?;
    let author = lock_actor(db).await?;
    if action == "start_enquiry" {
        if !flag(&author, "enquiries")? {
            return Err(DENIED);
        }
        if expected != 0 {
            return Err(BAD);
        }
        return start(db, &key, payload).await;
    }
    let entry = load(db, &key).await?;
    if !flag(&author, "manager")? {
        company_scope(db, &key, entry.as_ref(), action, payload).await?
    }
    if action == "save" {
        fields(payload, &["run", "content"])?;
        if !payload["run"].is_object()
            || !payload["content"].is_object()
            || payload["content"]["title"]
                .as_str()
                .is_some_and(|s| s.chars().count() > 200)
        {
            return Err(BAD);
        }
        if entry.is_none() && expected == 0 {
            return insert(db, &key, payload, None).await;
        }
    }
    let draft = entry.ok_or(DENIED)?;
    if draft.enquiry.is_some()
        && (action == "duplicate"
            || !flag(&author, "enquiries")?
            || (action == "save"
                && payload["run"]["organisation_id"] != draft.payload["run"]["organisation_id"]))
    {
        return Err(DENIED);
    }
    if expected == draft.revision || expected.checked_add(1) == Some(draft.revision) {
        match (action, draft.state.as_str()) {
            ("create_course", "created") => return response(db, &key).await,
            ("discard", "discarded") => return discarded(db, &key).await,
            ("save", "editing") if &draft.payload == payload => return response(db, &key).await,
            _ => {}
        }
    }
    if draft.state != "editing" || draft.revision != expected {
        return Err(STALE);
    }
    let next = expected.checked_add(1).ok_or(STALE)?;
    let (state, data, run, step) = match action {
        "save" => ("editing", payload.to_string(), None, None),
        "discard" => ("discarded", "{}".into(), None, None),
        "duplicate" => {
            fields(payload, &["new_id"])?;
            let dest = optional_id(payload, "new_id")?.ok_or(BAD)?;
            if key == dest {
                return Err(BAD);
            }
            if let Some(old) = load(db, &dest).await? {
                if old.enquiry.is_some()
                    || old.state != "editing"
                    || old.revision != 1
                    || old.payload != draft.payload
                {
                    return Err(STALE);
                }
                return response(db, &dest).await;
            }
            return insert(db, &dest, &draft.payload, None).await;
        }
        "create_course" => {
            let run = confirm(db, &key, &draft, payload, flag(&author, "internal")?).await?;
            (
                "created",
                "{}".into(),
                Some(run),
                payload["next_action"].as_str(),
            )
        }
        _ => return Err(BAD),
    };
    sqlx::query("update private.creator_edit_drafts set revision=$2,payload=$3::text::jsonb,state=$4,course_run_id=$5::text::uuid,next_action=$6,updated_at=$7::text::timestamptz where id=$1::text::uuid and revision=$8 returning id")
 .bind(&key).bind(next).bind(data).bind(state).bind(run).bind(step).bind(utc(Timestamp::now())).bind(expected).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    if action == "discard" {
        discarded(db, &key).await
    } else {
        response(db, &key).await
    }
}
