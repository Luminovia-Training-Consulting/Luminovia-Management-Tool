//! Published events, management pagination, version checks and request replay.
use super::*;
fn fifty() -> u16 {
    50
}
fn empty() -> Value {
    json!({})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Page {
    p_from: String,
    p_to: String,
    #[serde(default)]
    p_manage: bool,
    #[serde(default)]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "fifty")]
    p_limit: u16,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct Command {
    pub(super) p_id: Option<String>,
    pub(super) p_action: String,
    pub(super) p_expected_version: i32,
    pub(super) p_request_id: String,
    #[serde(default = "empty")]
    pub(super) p_payload: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    title: String,
    description: String,
    starts_at: String,
    ends_at: String,
    link_url: String,
    time_zone: String,
}
fn valid_link(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if !secure_url(value) {
        return false;
    }
    let host = value[8..]
        .split(['/', ':', '?', '#'])
        .next()
        .unwrap_or_default();
    if host.len() > 253
        || host
            .split('.')
            .any(|s| s.is_empty() || s.len() > 63 || s.starts_with('-') || s.ends_with('-'))
    {
        return false;
    }
    !host.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        || host.parse::<std::net::Ipv4Addr>().is_ok()
}
impl Event {
    fn validate(&self) -> Result<(Timestamp, Timestamp)> {
        if !(1..=200).contains(&self.title.trim_matches(' ').chars().count())
            || self.description.chars().count() > 8000
            || !valid_link(&self.link_url)
        {
            return Err(BAD);
        }
        zone(&self.time_zone)?;
        span(&self.starts_at, &self.ends_at)
    }
}
pub(super) fn values(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"title":text(r,"title")?,"description":text(r,"description")?,"link_url":text(r,"link_url")?,
 "starts_at":date(r,"starts_at")?,"ends_at":date(r,"ends_at")?,"time_zone":text(r,"time_zone")?}),
    )
}
fn item(r: &PgRow) -> Result<Value> {
    let mut data = values(r)?;
    data["id"] = json!(text(r, "id")?);
    data["version"] = json!(r.try_get::<i32, _>("version")?);
    data["published"] = json!(r.try_get::<bool, _>("published")?);
    data["archived_at"] = json!(date(r, "archived_at")?);
    data["updated_at"] = json!(date(r, "updated_at")?);
    Ok(data)
}
pub(super) async fn manager(db: &mut PgConnection) -> Result<()> {
    if !sqlx::query_scalar::<_, bool>("select manager from private.planner_access")
        .fetch_optional(db)
        .await?
        .unwrap_or_default()
    {
        return Err(DENIED);
    }
    Ok(())
}
pub(in super::super) async fn list(db: &mut PgConnection, p: Page) -> Result<Value> {
    if p.p_manage {
        manager(db).await?
    }
    let (from, to) = range(&p.p_from, &p.p_to)?;
    if !(1..=100).contains(&p.p_limit)
        || p.p_search.chars().count() > 160
        || p.p_before_at.is_some() != p.p_before_id.is_some()
    {
        return Err(BAD);
    }
    let before = p.p_before_at.as_deref().map(moment).transpose()?.map(utc);
    let search = crate::invoice_repository::text_case::Case::term(db, &p.p_search).await?;
    let id = p.p_before_id.as_deref().map(key).transpose()?;
    let mut rows=sqlx::query("select id::text,title,description,link_url,time_zone,starts_at::text,ends_at::text,version,published,archived_at::text,updated_at::text
 from private.planner_global e where e.starts_at<$2::text::timestamptz and e.ends_at>$1::text::timestamptz
 and ($3 or (e.published and e.archived_at is null)) and ($4='' or strpos(lower(e.title||' '||e.description),$4)>0)
 and ($5::text is null or (e.updated_at,e.id)<($5::text::timestamptz,$6::text::uuid))
 order by e.updated_at desc,e.id desc limit $7")
 .bind(from).bind(to).bind(p.p_manage).bind(search).bind(before).bind(id)
 .bind(i64::from(p.p_limit)+1).fetch_all(db).await?;
    let more = rows.len() > usize::from(p.p_limit);
    rows.truncate(usize::from(p.p_limit));
    let items = rows.iter().map(item).collect::<Result<Vec<_>>>()?;
    let cursor = if more {
        let last = items.last().ok_or(INVALID)?;
        json!({"at":last["updated_at"],"id":last["id"]})
    } else {
        Value::Null
    };
    Ok(json!({"items":items,"has_more":more,"next_cursor":cursor}))
}
pub(super) async fn lock(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    sqlx::query("select id::text,title,description,link_url,time_zone,starts_at::text,ends_at::text,version,published,archived_at::text,updated_at::text
 from private.planner_write_global where id=$1::text::uuid for update").bind(id).fetch_optional(db).await?.ok_or(DENIED)
}
pub(in super::super) async fn manage(db: &mut PgConnection, p: Command) -> Result<Value> {
    manager(db).await?;
    let request = key(&p.p_request_id)?;
    let id = p.p_id.as_deref().map(key).transpose()?;
    let version = p.p_expected_version;
    let action = p.p_action.as_str();
    if version < 0
        || !matches!(
            action,
            "save" | "publish" | "unpublish" | "archive" | "recover"
        )
        || !p.p_payload.is_object()
    {
        return Err(BAD);
    }
    let parameters = json!({"id":id,"action":action,"version":version,"payload":p.p_payload});
    if let Some((payload,result))=sqlx::query_as::<_,(String,String)>("select payload::text,result::text from private.planner_write_requests where request_id=$1::text::uuid")
 .bind(&request).fetch_optional(&mut *db).await?{
 if serde_json::from_str::<Value>(&payload).map_err(|_|INVALID)?!=parameters{return Err(BAD)}
 return serde_json::from_str(&result).map_err(|_|INVALID)
 }
    let previous = if let Some(k) = &id {
        let r = lock(db, k).await?;
        if r.try_get::<i32, _>("version")? != version {
            return Err(STALE);
        }
        Some(r)
    } else if action == "save" && version == 0 {
        None
    } else {
        return Err(BAD);
    };
    let next = version.checked_add(1).ok_or(STALE)?;
    let at = utc(Timestamp::now());
    let mut target = id;
    if action == "save" {
        let event: Event = serde_json::from_value(p.p_payload).map_err(|_| BAD)?;
        let (a, b) = event.validate()?;
        if let Some(old) = previous {
            if date(&old, "archived_at")?.is_some() {
                return Err(BAD);
            }
            let done = sqlx::query(
                crate::invoice_repository::business_activity::REVIEWED_UPDATED_PLANNER_WRITE_GLOBAL,
            )
            .bind(event.title.trim_matches(' '))
            .bind(event.description)
            .bind(event.link_url)
            .bind(utc(a))
            .bind(utc(b))
            .bind(event.time_zone)
            .bind(next)
            .bind(&at)
            .bind(&target)
            .bind(version)
            .execute(&mut *db)
            .await?;
            if done.rows_affected() != 1 {
                return Err(STALE);
            }
        } else {
            target = Some(
                sqlx::query_scalar(
                    crate::invoice_repository::business_activity::CREATED_PLANNER_WRITE_GLOBAL,
                )
                .bind(event.title.trim_matches(' '))
                .bind(event.description)
                .bind(event.link_url)
                .bind(utc(a))
                .bind(utc(b))
                .bind(event.time_zone)
                .fetch_one(&mut *db)
                .await?,
            );
        }
    } else {
        if p.p_payload != empty() {
            return Err(BAD);
        }
        let row = previous.ok_or(BAD)?;
        let archived = date(&row, "archived_at")?.is_some();
        let live = row.try_get::<bool, _>("published")?;
        if archived && matches!(action, "publish" | "unpublish") {
            return Err(BAD);
        }
        match action {
            "publish" if !live => {
                serde_json::from_value::<Event>(values(&row)?)
                    .map_err(|_| BAD)?
                    .validate()?;
            }
            "unpublish" if live => (),
            "archive" if !archived => (),
            "recover" if archived => (),
            _ => return Err(STALE),
        }
        let done = sqlx::query(
            crate::invoice_repository::business_activity::REVIEWED_UPDATED_PLANNER_WRITE_GLOBAL_2,
        )
        .bind(action == "publish")
        .bind((action == "archive").then_some(&at))
        .bind(next)
        .bind(&at)
        .bind(&target)
        .bind(version)
        .execute(&mut *db)
        .await?;
        if done.rows_affected() != 1 {
            return Err(STALE);
        }
    }
    let id = target.ok_or(INVALID)?;
    let result = item(&lock(db, &id).await?)?;
    sqlx::query(
        "insert into private.planner_write_requests(actor_id,request_id,payload,result)
 values(auth.uid(),$1::text::uuid,$2::text::jsonb,$3::text::jsonb)",
    )
    .bind(request)
    .bind(parameters.to_string())
    .bind(result.to_string())
    .execute(&mut *db)
    .await?;
    sqlx::query(crate::admin_activity::PLANNER_WRITE_AUDIT)
        .bind(format!("calendar.global_{action}"))
        .bind(id)
        .execute(db)
        .await?;
    Ok(result)
}
