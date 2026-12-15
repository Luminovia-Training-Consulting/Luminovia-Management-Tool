//! Support mutations share a request ledger and one serialisation key per actor.
use super::super::period::stamp;
use super::*;

async fn limited(
    db: &mut PgConnection,
    sql: &'static str,
    threshold: usize,
    minutes: i64,
    now: jiff::Timestamp,
) -> Result<bool> {
    let facts = sqlx::query_scalar::<_, String>(sql).fetch_all(db).await?;
    let Some(at) = facts.get(threshold - 1) else {
        return Ok(false);
    };
    Ok(stamp(at)?
        > now
            .checked_sub(jiff::SignedDuration::from_secs(minutes * 60))
            .map_err(|_| INVALID)?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    p_request_id: String,
    p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    p_request_id: String,
    p_payload: Value,
    p_action: String,
    p_ticket_id: String,
    p_expected_version: i32,
}

fn keys(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .ok_or(BAD)?
        .keys()
        .any(|k| !allowed.contains(&k.as_str()))
    {
        return Err(BAD);
    }
    Ok(())
}
fn text<'a>(v: &'a Value, k: &str, max: usize) -> Result<&'a str> {
    let s = v[k].as_str().ok_or(BAD)?.trim_matches(' ');
    if s.is_empty() {
        return Err(BAD);
    }
    search(s, max)?;
    Ok(s)
}
fn optional(v: &Value) -> Result<Option<String>> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => Ok(Some(id(s)?)),
        _ => Err(BAD),
    }
}
async fn serialise(db: &mut PgConnection) -> Result<()> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('support:'||auth.uid()::text,0))")
        .execute(db)
        .await?;
    Ok(())
}
async fn retry(db: &mut PgConnection, token: &str, signature: &str) -> Result<Option<Value>> {
    let prior:Option<(bool,String)>=sqlx::query_as("select signature=$2::text::jsonb,ticket_id::text from private.assist_write_requests where request_id=$1::text::uuid")
 .bind(token).bind(signature).fetch_optional(db).await?;
    match prior {
        Some((false, _)) => Err(BAD),
        Some((true, key)) => Ok(Some(json!(key))),
        None => Ok(None),
    }
}
async fn receipt(
    db: &mut PgConnection,
    token: &str,
    signature: &str,
    key: &str,
    action: &str,
) -> Result<()> {
    let at = jiff::Timestamp::now().to_string();
    sqlx::query("insert into private.assist_write_requests(actor_id,request_id,signature,ticket_id,created_at) values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::uuid,$4::text::timestamptz)")
 .bind(token).bind(signature).bind(key).bind(at).execute(&mut *db).await?;
    audit(db, &format!("support.{action}"), key).await
}
type Links = [Option<String>; 3];
const RELATED: [&str; 3] = ["course_run_id", "claim_id", "organisation_id"];
async fn links(db: &mut PgConnection, v: &Value, old: Links) -> Result<Links> {
    let partial = v.get("partial").is_some();
    if partial && (v["partial"] != true || !RELATED.iter().any(|k| v.get(*k).is_some())) {
        return Err(BAD);
    }
    let mut next = old.clone();
    if (!partial || v.get("course_run_id").is_some())
        && (old[0].is_some() || !v["course_run_id"].is_null())
    {
        topics::scope(db).await?;
    }
    for (i, column) in RELATED.iter().enumerate() {
        if partial && v.get(*column).is_none() {
            continue;
        }
        if partial && v[*column] == "" {
            return Err(BAD);
        }
        next[i] = optional(&v[*column])?;
        let query = [
            "select id from private.assist_courses where id=$1::text::uuid",
            "select id from private.assist_claims where id=$1::text::uuid",
            "select id from private.assist_organisations where id=$1::text::uuid",
        ][i];
        // A hidden link cannot be cleared by a legacy replacement or overwritten by a partial edit.
        for key in old[i]
            .iter()
            .filter(|_| old[i] != next[i])
            .chain(next[i].iter())
        {
            sqlx::query(query)
                .bind(key)
                .fetch_optional(&mut *db)
                .await?
                .ok_or(DENIED)?;
        }
    }
    Ok(next)
}
pub(super) async fn create(db: &mut PgConnection, p: Create) -> Result<Value> {
    lock(db).await?;
    let token = id(&p.p_request_id)?;
    let v = &p.p_payload;
    keys(
        v,
        &[
            "title",
            "description",
            "category",
            "course_run_id",
            "claim_id",
            "organisation_id",
        ],
    )?;
    let title = text(v, "title", 200)?;
    let description = text(v, "description", 12000)?;
    let category = v["category"].as_str().ok_or(BAD)?;
    if !matches!(
        category,
        "technical"
            | "account"
            | "assignment"
            | "scheduling"
            | "documents"
            | "contract"
            | "invoice"
            | "general"
            | "feature"
    ) {
        return Err(BAD);
    }
    let signature = json!({"action":"create","payload":v}).to_string();
    serialise(db).await?;
    if let Some(result) = retry(db, &token, &signature).await? {
        return Ok(result);
    }
    let observed = jiff::Timestamp::now();
    let throttled=limited(db,"select created_at::text from private.assist_write_tickets t where created_at is not null order by t.created_at desc limit 10",10,15,observed).await?;
    if throttled {
        return Err(ReadError::TooLarge);
    }
    let [course, claim, organisation] = links(db, v, [None, None, None]).await?;
    let key: String = sqlx::query_scalar(
        crate::invoice_repository::business_activity::CREATED_ASSIST_WRITE_TICKETS,
    )
    .bind(title)
    .bind(description)
    .bind(category)
    .bind(course)
    .bind(claim)
    .bind(organisation)
    .fetch_one(&mut *db)
    .await?;
    sqlx::query("insert into private.assist_write_events(ticket_id,actor_id,action) values($1::text::uuid,auth.uid(),'created')").bind(&key).execute(&mut *db).await?;
    receipt(db, &token, &signature, &key, "created").await?;
    sqlx::query("insert into private.assist_write_alerts(user_id,kind,resource_id) select id,'support_update',$1::text::uuid from private.assist_write_staff where id<>auth.uid() on conflict do nothing").bind(&key).execute(db).await?;
    Ok(json!(key))
}

async fn attach(db: &mut PgConnection, key: &str, v: &Value, manager: bool) -> Result<bool> {
    keys(v, &["document_id", "internal"])?;
    let internal = v["internal"].as_bool().ok_or(BAD)?;
    if internal && !manager {
        return Err(DENIED);
    }
    let document = id(v["document_id"].as_str().ok_or(BAD)?)?;
    let current:Option<String>=sqlx::query_scalar("select current_version_id::text from private.assist_update_documents where id=$1::text::uuid for update")
 .bind(&document).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let current = current.ok_or(DENIED)?;
    let versions:Vec<(String,String,bool,i32)>=sqlx::query_as("select id::text,status::text,sha256 is not null,version from private.assist_update_versions where document_id=$1::text::uuid limit 2").bind(&document).fetch_all(&mut *db).await?;
    if !matches!(versions.as_slice(),[(version,status,true,1)] if *version==current && status=="clean")
    {
        return Err(DENIED);
    }
    sqlx::query("insert into private.assist_update_files(ticket_id,document_id,version_id,attached_by,internal) values($1::text::uuid,$2::text::uuid,$3::text::uuid,auth.uid(),$4)").bind(key).bind(document).bind(current).bind(internal).execute(db).await?;
    Ok(internal)
}
async fn notify(
    db: &mut PgConnection,
    key: &str,
    requester: &str,
    assignee: Option<&str>,
) -> Result<()> {
    let at = jiff::Timestamp::now().to_string();
    let target: Option<String> = sqlx::query_scalar(
        "select id::text from private.assist_write_staff where id=$1::text::uuid",
    )
    .bind(assignee)
    .fetch_optional(&mut *db)
    .await?;
    sqlx::query("insert into private.assist_write_alerts(user_id,kind,resource_id)
 select recipient,'support_update',$1::text::uuid from (select $2::text::uuid recipient union select id from private.assist_write_staff where $3::text is null or id=$3::text::uuid) recipients where recipient<>auth.uid()
 on conflict(user_id,kind,resource_id) do update set read_at=null,created_at=$4::text::timestamptz")
 .bind(key).bind(requester).bind(target).bind(at).execute(db).await?;
    Ok(())
}
async fn transition(
    db: &mut PgConnection,
    key: &str,
    from: &str,
    to: &str,
    reopen: bool,
    expired: bool,
) -> Result<()> {
    let query = if reopen {
        if expired || !matches!(from, "resolved" | "closed") {
            return Err(BAD);
        }
        crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_STATUS
    } else {
        match (from, to) {
            ("open" | "waiting_for_user", "in_progress") | ("in_progress", "waiting_for_user") => {
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_2
            }
            ("in_progress" | "waiting_for_user", "resolved") => {
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_3
            }
            ("resolved", "closed") => {
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_STATUS_4
            }
            _ => return Err(BAD),
        }
    };
    let mut write = sqlx::query(query).bind(key).bind(to);
    if !reopen && matches!(to, "resolved" | "closed") {
        write = write.bind(crate::invoice_repository::period::write_time());
    }
    write.execute(db).await?;
    Ok(())
}
pub(super) async fn update(db: &mut PgConnection, p: Update) -> Result<Value> {
    let manager = lock(db).await?.0;
    let key = id(&p.p_ticket_id)?;
    let token = id(&p.p_request_id)?;
    let action = p.p_action.as_str();
    let v = &p.p_payload;
    if !v.is_object()
        || !matches!(
            action,
            "reply"
                | "internal_note"
                | "status"
                | "assign"
                | "priority"
                | "reopen"
                | "links"
                | "attach"
        )
    {
        return Err(BAD);
    }
    let signature =
        json!({"ticket":key,"action":action,"payload":v,"version":p.p_expected_version})
            .to_string();
    sqlx::query("select set_config('luminovia.support_ticket',$1,true)")
        .bind(&key)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.assist_tickets where id=$1::text::uuid")
        .bind(&key)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    serialise(db).await?;
    let ticket=sqlx::query("select requester_id::text,status::text,assigned_to::text,version,closed_at::text,course_run_id::text,claim_id::text,organisation_id::text from private.assist_update_ticket for update")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if let Some(result) = retry(db, &token, &signature).await? {
        return Ok(result);
    }
    let observed = jiff::Timestamp::now();
    let version: i32 = ticket.try_get(3)?;
    if version != p.p_expected_version {
        return Err(ReadError::Conflict);
    }
    let throttled=limited(db,"select created_at::text from private.assist_write_requests t where created_at is not null order by t.created_at desc limit 30",30,1,observed).await?;
    let next_version = version.checked_add(1).ok_or(ReadError::TooLarge)?;
    if throttled {
        return Err(ReadError::TooLarge);
    }
    if !manager
        && matches!(
            action,
            "internal_note" | "status" | "assign" | "priority" | "links"
        )
    {
        return Err(DENIED);
    }
    let status: &str = ticket.try_get(1)?;
    let mut assignee: Option<String> = ticket.try_get(2)?;
    if matches!(action, "reply" | "internal_note" | "attach")
        && matches!(status, "resolved" | "closed")
    {
        return Err(BAD);
    }
    let mut internal = false;
    let mut reason = "";
    let mut previous = None;
    let mut target = None;
    match action {
        "reply" | "internal_note" => {
            keys(v, &["body"])?;
            internal = action == "internal_note";
            sqlx::query(
                crate::invoice_repository::business_activity::CREATED_ASSIST_UPDATE_MESSAGES,
            )
            .bind(&key)
            .bind(text(v, "body", 12000)?)
            .bind(internal)
            .execute(&mut *db)
            .await?;
        }
        "status" | "reopen" => {
            keys(v, &["reason", "status"])?;
            reason = text(v, "reason", 2000)?;
            let reopen = action == "reopen";
            let next = if reopen {
                "open"
            } else {
                v["status"].as_str().ok_or(BAD)?
            };
            let cutoff = reopen_cutoff(observed)?;
            let expired = !manager
                && ticket
                    .try_get::<Option<&str>, _>(4)?
                    .map(stamp)
                    .transpose()?
                    .is_some_and(|t| t <= cutoff);
            transition(db, &key, status, next, reopen, expired).await?;
            previous = Some(status);
            target = Some(next);
        }
        "assign" => {
            keys(v, &["user_id"])?;
            assignee = optional(&v["user_id"])?;
            if let Some(user) = &assignee {
                sqlx::query("select id from private.assist_write_staff where id=$1::text::uuid")
                    .bind(user)
                    .fetch_optional(&mut *db)
                    .await?
                    .ok_or(BAD)?;
            }
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER).bind(&assignee).bind(&key).execute(&mut *db).await?;
        }
        "priority" => {
            keys(v, &["priority"])?;
            let priority = v["priority"].as_str().ok_or(BAD)?;
            if !matches!(priority, "low" | "normal" | "high" | "urgent") {
                return Err(BAD);
            }
            sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER_2,
            )
            .bind(priority)
            .bind(&key)
            .execute(&mut *db)
            .await?;
        }
        "links" => {
            keys(
                v,
                &["partial", "course_run_id", "claim_id", "organisation_id"],
            )?;
            let [course, claim, organisation] = links(
                db,
                v,
                [ticket.try_get(5)?, ticket.try_get(6)?, ticket.try_get(7)?],
            )
            .await?;
            sqlx::query(crate::invoice_repository::business_activity::REVIEWED_UPDATED_ASSIST_UPDATE_MANAGER_3).bind(course).bind(claim).bind(organisation).bind(&key).execute(&mut *db).await?;
            internal = true;
        }
        "attach" => internal = attach(db, &key, v, manager).await?,
        _ => return Err(BAD),
    }
    let updated =
        sqlx::query(crate::invoice_repository::business_activity::UPDATED_ASSIST_UPDATE_TICKET)
            .bind(&key)
            .bind(next_version)
            .bind(version)
            .bind(jiff::Timestamp::now().to_string())
            .execute(&mut *db)
            .await?;
    if updated.rows_affected() != 1 {
        return Err(ReadError::Conflict);
    }
    sqlx::query("insert into private.assist_write_events(ticket_id,actor_id,action,reason,previous_status,new_status,internal) values($1::text::uuid,auth.uid(),$2,$3,$4,$5,$6)")
 .bind(&key).bind(action).bind(reason).bind(previous).bind(target).bind(internal).execute(&mut *db).await?;
    receipt(db, &token, &signature, &key, action).await?;
    if !internal {
        notify(db, &key, ticket.try_get(0)?, assignee.as_deref()).await?
    }
    Ok(json!(key))
}
