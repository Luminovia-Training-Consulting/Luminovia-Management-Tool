use super::*;
mod dao;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "DeleteChatArchiveInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Delete {
    p_room_id: String,
    p_archive_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReadChatArchiveInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Read {
    p_room_id: String,
    p_archive_id: String,
    p_before_position: Option<i32>,
}

pub(super) async fn remove(db: &mut PgConnection, q: Delete) -> Result<Value> {
    let scope = Scope::load(db, &q.p_room_id).await?;
    let id = uuid(&q.p_archive_id)?;
    crate::invoice_repository::context_dao::Lock::key(format!("chat-archive:{}", scope.actor))
        .acquire(&mut *db)
        .await?;
    let deleted = dao::remove(db, &id).await? == 1;
    if deleted {
        audit(db, "chat.archive.removed", &id).await?;
    }
    Ok(json!({"deleted":deleted}))
}

fn summary(row: &dao::Summary, count: usize) -> Result<Value> {
    Ok(json!({
        "id": row.0,
        "source": row.1,
        "source_exported_at": instant(&row.2)?,
        "imported_at": instant(&row.3)?,
        "message_count": count
    }))
}
pub(super) async fn list(db: &mut PgConnection, q: Room) -> Result<Value> {
    Scope::load(db, &q.p_room_id).await?;
    let mut counts = HashMap::<String, usize>::new();
    for (id, count) in dao::counts(db).await? {
        counts.insert(id, usize::try_from(count.max(0)).unwrap_or(usize::MAX));
    }
    let mut items = Vec::new();
    for r in dao::list(db).await? {
        items.push(summary(&r, counts.remove(&r.0).unwrap_or_default())?);
    }
    Ok(json!({"items":items}))
}
pub(super) async fn read(db: &mut PgConnection, q: Read) -> Result<Value> {
    Scope::load(db, &q.p_room_id).await?;
    let id = uuid(&q.p_archive_id)?;
    if q.p_before_position
        .is_some_and(|p| !(1..=2000).contains(&p))
    {
        return Err(BAD);
    }
    let saved = dao::get(db, &id).await?.ok_or(DENIED)?;
    let visible: HashSet<String> = dao::visible(db, &id).await?.into_iter().collect();
    let mut rows = dao::messages(db, &id, q.p_before_position.unwrap_or(2001)).await?;
    let more = rows.len() > 100;
    rows.truncate(100);
    rows.reverse();
    let cursor = rows.first().filter(|_| more).map(|r| r.0);
    let ids: Vec<_> = rows.iter().map(|r| r.1.clone()).collect();
    let mut files = attachments(db, &ids).await?;
    let mut inputs = Vec::new();
    for (pos, _, cipher) in &mut rows {
        inputs.push((format!("archive:{id}:{pos}"), std::mem::take(cipher)));
    }
    let decoded = if inputs.is_empty() {
        vec![]
    } else {
        chat::decrypt_many(db, inputs).await?
    };
    if decoded.len() != rows.len() {
        return Err(INVALID);
    }
    let mut messages = Vec::new();
    for ((position, message, _), body) in rows.into_iter().zip(decoded) {
        let mut item: Value = serde_json::from_str(&body).map_err(|_| INVALID)?;
        if item["id"].as_str() != Some(message.as_str()) {
            return Err(INVALID);
        }
        let hash = item
            .as_object_mut()
            .ok_or(INVALID)?
            .remove("attachment_hash");
        item["attachment"] = files
            .remove(&message)
            .filter(|file| {
                hash.as_ref().and_then(Value::as_str) == Some(digest(&canonical(file)).as_str())
            })
            .unwrap_or(Value::Null);
        if !item["reply_to_id"]
            .as_str()
            .is_some_and(|key| visible.contains(key))
        {
            item["reply_to_id"] = Value::Null;
        }
        item["position"] = json!(position);
        messages.push(item);
    }
    Ok(
        json!({"archive":summary(&saved,visible.len())?,"messages":messages,"next_before_position":cursor}),
    )
}
