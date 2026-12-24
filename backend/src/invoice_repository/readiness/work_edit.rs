//! Reuse a single command for manual tasks and training escalations.
//! A retry must reproduce the original payload, even after subsequent edits.
use super::super::work;
use super::*;
#[path = "work_edit/dao.rs"]
mod dao;
use crate::invoice_repository::write_limits::Capacity;
pub(super) use dao::signatures;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveWorkTaskInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Save {
    p_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(type = "JsonValue"))]
    p_payload: Value,
    p_expected_version: i32,
    p_client_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fields {
    title: String,
    description: String,
    state: String,
    due_at: Value,
    time_zone: String,
    scope: String,
    assignee_id: String,
    source_message_id: Value,
}
impl Save {
    pub(super) fn new(payload: Value) -> Result<Self> {
        let key = crate::invoice_repository::request_keys::fresh()?;
        Ok(Self {
            p_id: None,
            p_payload: payload,
            p_expected_version: 0,
            p_client_id: Some(key),
        })
    }
}
async fn one(db: &mut PgConnection, key: &str) -> Result<Value> {
    work::task_json(work::task(db, key).await?.ok_or(DENIED)?)
}
pub(super) async fn save(db: &mut PgConnection, p: Save) -> Result<Value> {
    let f: Fields = serde_json::from_value(p.p_payload.clone()).map_err(|_| BAD)?;
    let title = f.title.trim();
    if !(1..=200).contains(&title.chars().count())
        || f.description.chars().count() > 8000
        || !matches!(f.state.as_str(), "open" | "doing" | "done" | "cancelled")
        || !matches!(f.scope.as_str(), "private" | "operations")
        || TimeZone::get(&f.time_zone).is_err()
        || f.due_at == ""
    {
        return Err(BAD);
    }
    let due = time(&f.due_at)?;
    if due.is_some_and(|x| !(946684800..4133980800).contains(&x.as_second())) {
        return Err(BAD);
    }
    let target = id(&f.assignee_id)?;
    let source = if f.source_message_id.is_null() {
        None
    } else {
        Some(id(f.source_message_id.as_str().ok_or(BAD)?)?)
    };
    let (me, manager, staff) = dao::actor(db).await?.ok_or(DENIED)?;
    if f.scope == "private" {
        if target != me {
            return Err(DENIED);
        }
        if let Some(key) = &source
            && !dao::source_exists(db, key).await?
        {
            return Err(DENIED);
        }
    } else {
        if !staff || source.is_some() {
            return Err(DENIED);
        }
        if !dao::person_exists(db, &target).await? {
            return Err(DENIED);
        }
    }
    if !dao::lock_profile(db).await? {
        return Err(DENIED);
    }
    let key: String;
    let mut before = None;
    if let Some(key_arg) = p.p_id {
        key = id(&key_arg)?;
        if !dao::lock_task(db, &key).await? {
            return Err(DENIED);
        }
        let current = one(db, &key).await?;
        if current["version"] != p.p_expected_version {
            return Err(STALE);
        }
        if current["source_message_id"] != json!(source) {
            return Err(BAD);
        }
        if (current["scope"] == "private" && f.scope == "operations")
            || (!manager
                && (current["assignee_id"] != target
                    || current["scope"] != f.scope
                    || (current["creator_id"] != me
                        && (current["title"] != f.title
                            || current["description"] != f.description
                            || time(&current["due_at"])? != due
                            || current["time_zone"] != f.time_zone))))
        {
            return Err(DENIED);
        }
        let version = p.p_expected_version.checked_add(1).ok_or(STALE)?;
        let edit = dao::TaskFields {
            title,
            description: f.description,
            state: f.state,
            due: due.map(utc),
            time_zone: f.time_zone,
            scope: f.scope,
            target: &target,
        };
        if !dao::update_task(db, &key, edit, version, utc(Timestamp::now())).await? {
            return Err(STALE);
        }
        before = Some(current);
    } else {
        if p.p_expected_version != 0 {
            return Err(BAD);
        }
        let client = id(p.p_client_id.as_deref().ok_or(BAD)?)?;
        dao::lock_creator(db, &me).await?;
        if let Some((existing, request)) = dao::existing(db, &client).await? {
            if decode(&request)? != p.p_payload {
                return Err(BAD);
            }
            return one(db, &existing).await;
        }
        if f.scope == "operations" && !manager {
            return Err(DENIED);
        }
        if Capacity::Tasks.full(db).await? {
            return Err(ReadError::TooLarge);
        }
        let edit = dao::TaskFields {
            title,
            description: f.description,
            state: f.state,
            due: due.map(utc),
            time_zone: f.time_zone,
            scope: f.scope,
            target: &target,
        };
        key = dao::create_task(db, edit, source, client, p.p_payload.to_string()).await?;
    }
    let result = one(db, &key).await?;
    dao::history(
        db,
        &key,
        before.as_ref().map(Value::to_string),
        result.to_string(),
    )
    .await?;
    if target != me
        && before.as_ref().is_none_or(|o| o["assignee_id"] != target)
        && dao::update_notice(db, &target, &key, utc(Timestamp::now())).await? == 0
    {
        crate::invoice_repository::notification_create::Notice::Task { user: &target }
            .insert(db, &key)
            .await?;
    }
    Ok(result)
}
