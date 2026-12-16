use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_room_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
}

pub(super) async fn messages(
    db: &mut PgConnection,
    scope: &Scope,
    rows: Vec<PgRow>,
) -> Result<Vec<Value>> {
    let mut inputs = Vec::with_capacity(rows.len());
    for row in &rows {
        let id = text(row, "id")?;
        inputs.push((
            format!("message:{id}:{}:body", scope.id),
            text(row, "body")?,
        ));
    }
    let bodies = if inputs.is_empty() {
        vec![]
    } else {
        chat::decrypt_many(db, inputs).await?
    };
    if bodies.len() != rows.len() {
        return Err(INVALID);
    }
    rows.into_iter()
        .zip(bodies)
        .map(|(r, body)| {
            Ok(json!({
            "id":text(&r,"id")?,"sender_name":text(&r,"display_name")?,"body":body,
            "created_at":time(&r,"created_at")?,"edited_at":optional_time(&r,"edited_at")?
            }))
        })
        .collect()
}
async fn load(
    db: &mut PgConnection,
    scope: &Scope,
    before: Option<(String, String)>,
    limit: i64,
) -> Result<(Vec<Value>, Option<(String, String)>)> {
    let mut rows=sqlx::query("select m.id::text,m.body,m.display_name,m.created_at::text,m.edited_at::text from private.archives_live m
 where ($1::text is null or (m.created_at,m.id)<($1::text::timestamptz,$2::text::uuid)) order by m.created_at desc,m.id desc limit $3")
 .bind(before.as_ref().map(|b|&b.0)).bind(before.as_ref().map(|b|&b.1)).bind(limit+1).fetch_all(&mut *db).await?;
    let next = if rows.len() > limit as usize {
        if limit == 2000 {
            return Err(ReadError::TooLarge);
        }
        rows.pop();
        let row = rows.last().ok_or(INVALID)?;
        Some((time(row, "created_at")?, text(row, "id")?))
    } else {
        None
    };
    rows.reverse();
    Ok((messages(db, scope, rows).await?, next))
}
pub(super) async fn history(db: &mut PgConnection, q: Page) -> Result<Value> {
    let scope = Scope::load(db, &q.p_room_id).await?;
    let before = match (q.p_before_at, q.p_before_id) {
        (None, None) => None,
        (Some(at), Some(id)) => Some((utc(at.parse().map_err(|_| BAD)?), uuid(&id)?)),
        _ => return Err(BAD),
    };
    let (mut items, next) = load(db, &scope, before, 500).await?;
    for item in &mut items {
        item.as_object_mut().ok_or(INVALID)?.remove("id");
    }
    Ok(
        json!({"format":HISTORY,"version":1,"exported_at":scope.observed,
 "room":{"kind":scope.kind,"title":scope.title},"has_older_messages":next.is_some(),
 "next_before_at":next.as_ref().map(|b|&b.0),"next_before_id":next.as_ref().map(|b|&b.1),"messages":items}),
    )
}
pub(super) async fn archive(db: &mut PgConnection, q: Room) -> Result<Value> {
    let scope = Scope::load(db, &q.p_room_id).await?;
    let (mut items, _) = load(db, &scope, None, 2000).await?;
    let ids = items
        .iter()
        .map(|v| v["id"].as_str().map(str::to_owned).ok_or(INVALID))
        .collect::<Result<Vec<_>>>()?;
    let mut files = attachments(db, &ids).await?;
    let replies: Vec<(String, String)> = sqlx::query_as(
        "select message_id::text,reply_to_id::text from private.archives_replies
 where message_id=any($1::text[]::uuid[]) and reply_to_id=any($1::text[]::uuid[])",
    )
    .bind(&ids)
    .fetch_all(&mut *db)
    .await?;
    let mut replies: HashMap<_, _> = replies.into_iter().collect();
    let mut reactions = HashMap::<String, BTreeMap<String, usize>>::new();
    for (id, emoji) in
        crate::invoice_repository::projection_dao::archives_reactions_for_many_message_id(&ids)
            .record_all::<(String, String)>(&mut *db)
            .await?
    {
        *reactions.entry(id).or_default().entry(emoji).or_default() += 1;
    }
    let mut size = 0;
    for (item, id) in items.iter_mut().zip(ids) {
        item["attachment"] = files.remove(&id).unwrap_or(Value::Null);
        item["reply_to_id"] = json!(replies.remove(&id));
        item["reactions"] = Value::Array(
            reactions
                .remove(&id)
                .unwrap_or_default()
                .into_iter()
                .map(|(emoji, count)| json!({"emoji":emoji,"count":count}))
                .collect(),
        );
        size += canonical(item).len();
        if size > MAX_BYTES {
            return Err(ReadError::TooLarge);
        }
    }
    let mut data = json!({"format":ARCHIVE,"version":1,"exported_at":scope.observed,
 "room":{"id":scope.id,"kind":scope.kind,"title":scope.title}});
    data["messages"] = Value::Array(items);
    let hash = digest(&canonical(&data));
    data["proof"] = json!(scope.proof(db, "file", &hash, None).await?);
    if canonical(&data).len() > MAX_BYTES {
        return Err(ReadError::TooLarge);
    }
    Ok(data)
}
