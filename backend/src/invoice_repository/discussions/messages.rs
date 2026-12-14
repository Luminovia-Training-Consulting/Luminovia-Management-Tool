use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Rooms {
    p_run_id: String,
}
fn size() -> i64 {
    50
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Messages {
    p_room_id: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "size")]
    p_limit: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    p_organisation_id: String,
    p_run_id: String,
    p_reason: String,
    p_before_at: Value,
    p_before_id: Value,
}
pub(super) async fn rooms(db: &mut PgConnection, p: Rooms) -> Result<Value> {
    sqlx::query("select set_config('luminovia.discussion_run',$1,true)")
        .bind(id(&p.p_run_id)?)
        .execute(&mut *db)
        .await?;
    require(db, "select id from private.discussion_course").await?;
    let rooms = sqlx::query_as::<_, (String, String, bool)>(
        "select id::text,title,can_post from private.discussion_rooms r order by r.title,r.id",
    )
    .fetch_all(db)
    .await?;
    Ok(Value::Array(
        rooms
            .into_iter()
            .map(|(id, title, can_post)| json!({"id":id,"title":title,"can_post":can_post}))
            .collect(),
    ))
}
pub(super) async fn messages(db: &mut PgConnection, p: Messages) -> Result<Value> {
    sqlx::query("select set_config('luminovia.discussion_room',$1,true)")
        .bind(id(&p.p_room_id)?)
        .execute(&mut *db)
        .await?;
    require(db, "select id from private.discussion_rooms").await?;
    let cursor = Cursor::new(p.p_before_at, p.p_before_id, p.p_limit, 100)?;
    let mut items = page(db, cursor, false).await?;
    items.reverse();
    Ok(Value::Array(items))
}
pub(super) async fn inspect(db: &mut PgConnection, p: Inspect) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let org = id(&p.p_organisation_id)?;
    sqlx::query("select set_config('luminovia.discussion_run',$1,true),set_config('luminovia.discussion_org',$2,true)").bind(&run).bind(&org).execute(&mut *db).await?;
    let premium: bool = sqlx::query_scalar("select premium from private.discussion_inspection")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let reason = p.p_reason.trim_matches(' ');
    if !(8..=300).contains(&reason.chars().count()) || reason.contains('\0') {
        return Err(BAD);
    }
    let cursor = Cursor::new(optional(p.p_before_at)?, optional(p.p_before_id)?, 51, 51)?;
    let mut items = page(db, cursor, true).await?;
    let next = if items.len() > 50 {
        items.truncate(50);
        json!({"at":items[49]["created_at"],"id":items[49]["id"]})
    } else {
        Value::Null
    };
    audit(db,"course.chat_inspected",Some(&run),json!({"organisation_id":org,"purpose":reason,"premium_enabled":premium,"returned_count":items.len()})).await?;
    Ok(json!({"items":items,"next_cursor":next}))
}
async fn page(db: &mut PgConnection, cursor: Cursor, inspection: bool) -> Result<Vec<Value>> {
    let rows=sqlx::query("select m.id::text,m.room_id::text,m.sender_id::text,m.sender_name,m.room_title,m.body,m.created_at::text,m.deleted_at::text,
 f.version_id::text,f.name,f.size_bytes::bigint from private.discussion_messages m left join private.discussion_files f on f.message_id=m.id
 where ($1::text is null or (m.created_at,m.id)<($1::text::timestamptz,$2::text::uuid)) order by m.created_at desc,m.id desc limit $3")
 .bind(cursor.at).bind(cursor.key).bind(cursor.limit).fetch_all(&mut *db).await?;
    let mut inputs = vec![];
    let mut indices = vec![];
    let mut items = vec![];
    for r in rows {
        let key = text(&r, "id")?;
        let attachment = if let Some(version) = r.try_get::<Option<&str>, _>("version_id")? {
            json!({"version_id":version,"name":text(&r,"name")?,"size_bytes":r.try_get::<i64,_>("size_bytes")?})
        } else {
            Value::Null
        };
        let mut item = json!({"id":key,"created_at":instant(text(&r,"created_at")?)?,"sender_name":text(&r,"sender_name")?,"body":null,"attachment":attachment});
        if inspection {
            item["room_title"] = json!(text(&r, "room_title")?);
        } else {
            item["sender_id"] = json!(text(&r, "sender_id")?);
            item["deleted_at"] = json!(
                r.try_get::<Option<&str>, _>("deleted_at")?
                    .map(instant)
                    .transpose()?
            );
        }
        if let Some(cipher) = r.try_get::<Option<String>, _>("body")? {
            let room = text(&r, "room_id")?;
            inputs.push((format!("message:{key}:{room}:body"), cipher));
            indices.push(items.len());
        }
        items.push(item)
    }
    if !inputs.is_empty() {
        let clear = chat::decrypt_many(db, inputs).await?;
        if clear.len() != indices.len() {
            return Err(INVALID);
        }
        for (i, s) in indices.into_iter().zip(clear) {
            items[i]["body"] = Value::String(s);
        }
    }
    Ok(items)
}
