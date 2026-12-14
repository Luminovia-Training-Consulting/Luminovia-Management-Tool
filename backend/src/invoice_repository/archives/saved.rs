use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delete {
    p_room_id: String,
    p_archive_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Read {
    p_room_id: String,
    p_archive_id: String,
    p_before_position: Option<i32>,
}

pub(super) async fn remove(db: &mut PgConnection, q: Delete) -> Result<Value> {
    let scope = Scope::load(db, &q.p_room_id).await?;
    let id = uuid(&q.p_archive_id)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("chat-archive:{}", scope.actor))
        .execute(&mut *db)
        .await?;
    let deleted = sqlx::query("delete from private.archives_write_remove where id=$1::text::uuid")
        .bind(&id)
        .execute(&mut *db)
        .await?
        .rows_affected()
        == 1;
    if deleted {
        audit(db, "chat.archive.removed", &id).await?;
    }
    Ok(json!({"deleted":deleted}))
}

fn summary(row: &PgRow, count: usize) -> Result<Value> {
    Ok(
        json!({"id":text(row,"id")?,"source":text(row,"source")?,"source_exported_at":time(row,"source_exported_at")?,
 "imported_at":time(row,"imported_at")?,"message_count":count}),
    )
}
pub(super) async fn list(db: &mut PgConnection, q: Room) -> Result<Value> {
    Scope::load(db, &q.p_room_id).await?;
    let mut counts = HashMap::<String, usize>::new();
    for id in
        sqlx::query_scalar::<_, String>("select archive_id::text from private.archives_entries")
            .fetch_all(&mut *db)
            .await?
    {
        *counts.entry(id).or_default() += 1;
    }
    let mut items = Vec::new();
    for r in sqlx::query("select a.id::text,a.source,a.source_exported_at::text,a.imported_at::text from private.archives_owned a order by a.imported_at desc,a.id").fetch_all(db).await?{
 items.push(summary(&r,counts.remove(&text(&r,"id")?).unwrap_or_default())?);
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
    let saved=sqlx::query("select id::text,source,source_exported_at::text,imported_at::text from private.archives_owned where id=$1::text::uuid")
 .bind(&id).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let visible: HashSet<String> = sqlx::query_scalar(
        "select message_id::text from private.archives_entries where archive_id=$1::text::uuid",
    )
    .bind(&id)
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .collect();
    let mut rows: Vec<(i32, String, String)> = sqlx::query_as(
        "select position::int,message_id::text,ciphertext from private.archives_entries
 where archive_id=$1::text::uuid and position<$2 order by position desc limit 101",
    )
    .bind(&id)
    .bind(q.p_before_position.unwrap_or(2001))
    .fetch_all(&mut *db)
    .await?;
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
