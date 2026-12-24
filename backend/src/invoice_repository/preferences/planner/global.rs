//! Published events, management pagination, version checks and request replay.
use super::*;
mod wire_read_dao;
fn fifty() -> u16 {
    50
}
fn empty() -> Value {
    json!({})
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "GlobalCalendarEventsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_from: String,
    p_to: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_manage: bool,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "fifty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<u16>", optional))]
    p_limit: u16,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ManageGlobalEventInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Command {
    pub(super) p_id: Option<String>,
    pub(super) p_action: String,
    pub(super) p_expected_version: i32,
    pub(super) p_request_id: String,
    #[serde(default = "empty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Value>", optional))]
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
fn page_item(r: &wire_read_dao::PageRow) -> Result<Value> {
    let timestamp = |value: &Option<String>| value.as_deref().map(instant).transpose();
    Ok(json!({
        "id": r.id,
        "title": r.title,
        "description": r.description,
        "link_url": r.link_url,
        "time_zone": r.time_zone,
        "starts_at": timestamp(&r.starts_at)?,
        "ends_at": timestamp(&r.ends_at)?,
        "version": r.version,
        "published": r.published,
        "archived_at": timestamp(&r.archived_at)?,
        "updated_at": timestamp(&r.updated_at)?,
    }))
}
pub(super) async fn manager(db: &mut PgConnection) -> Result<()> {
    if !wire_read_dao::manager(db).await?.unwrap_or_default() {
        return Err(DENIED);
    }
    Ok(())
}
async fn list_window(db: &mut PgConnection, args: wire_read_dao::ListArgs) -> Result<Value> {
    let (rows, more) = wire_read_dao::list(db, args).await?;
    let items = rows.iter().map(page_item).collect::<Result<Vec<_>>>()?;
    let cursor = if more {
        let last = items.last().ok_or(INVALID)?;
        json!({"at":last["updated_at"],"id":last["id"]})
    } else {
        Value::Null
    };
    Ok(json!({"items":items,"has_more":more,"next_cursor":cursor}))
}
pub(super) async fn published(db: &mut PgConnection, from: String, to: String) -> Result<Value> {
    list_window(
        db,
        wire_read_dao::ListArgs {
            from,
            to,
            manage: false,
            search: String::new(),
            before: None,
            id: None,
            limit: 100,
        },
    )
    .await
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
    list_window(
        db,
        wire_read_dao::ListArgs {
            from,
            to,
            manage: p.p_manage,
            search,
            before,
            id,
            limit: p.p_limit,
        },
    )
    .await
}
pub(super) async fn lock(db: &mut PgConnection, id: &str) -> Result<PgRow> {
    crate::invoice_repository::projection_dao::planner_write_global_for_id(id)
        .row_optional(db)
        .await?
        .ok_or(DENIED)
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
    if let Some((payload, result)) = wire_read_dao::receipt(db, &request).await? {
        if serde_json::from_str::<Value>(&payload).map_err(|_| INVALID)? != parameters {
            return Err(BAD);
        }
        return serde_json::from_str(&result).map_err(|_| INVALID);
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
        let fields = calendar_dao::Event {
            title: event.title.trim_matches(' '),
            description: &event.description,
            link: &event.link_url,
            start: utc(a),
            end: utc(b),
            zone: &event.time_zone,
        };
        if let Some(old) = previous {
            if date(&old, "archived_at")?.is_some() {
                return Err(BAD);
            }
            if calendar_dao::update_global(
                db,
                target.as_deref().ok_or(INVALID)?,
                version,
                next,
                &at,
                calendar_dao::Edit::Details(&fields),
            )
            .await?
                != 1
            {
                return Err(STALE);
            }
        } else {
            target = Some(calendar_dao::create_global(db, &fields).await?);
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
        if calendar_dao::update_global(
            db,
            target.as_deref().ok_or(INVALID)?,
            version,
            next,
            &at,
            calendar_dao::Edit::State {
                published: action == "publish",
                archived: action == "archive",
            },
        )
        .await?
            != 1
        {
            return Err(STALE);
        }
    }
    let id = target.ok_or(INVALID)?;
    let result = item(&lock(db, &id).await?)?;
    crate::invoice_repository::insert_dao::planner_write_requests(
        &mut *db,
        &request,
        &parameters.to_string(),
        &result.to_string(),
    )
    .await?;
    crate::invoice_repository::journal_dao::planner_write_audit(
        db,
        &(format!("calendar.global_{action}")),
        &id,
    )
    .await?;
    Ok(result)
}
