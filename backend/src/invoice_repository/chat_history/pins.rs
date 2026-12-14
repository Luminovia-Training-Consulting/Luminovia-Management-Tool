use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    p_message_id: String,
    p_pinned: bool,
}
pub(super) async fn list(db: &mut PgConnection, p: Room) -> Result<Value> {
    if !scope(db, &p.p_room_id).await?.topic {
        return Err(DENIED);
    }
    let mut rows = sqlx::query_scalar::<_, String>(
        "select to_jsonb(p)::text from private.history_topic_pins p order by pinned_at desc,id",
    )
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .map(decode)
    .collect::<Result<Vec<_>>>()?;
    reveal(db, &mut rows).await?;
    Ok(Value::Array(
        rows.iter()
            .map(|r| fields(r, "id sender_name body created_at"))
            .collect(),
    ))
}
pub(super) async fn set(db: &mut PgConnection, p: Change) -> Result<Value> {
    let target = id(&p.p_message_id)?;
    sqlx::query("select set_config('luminovia.history_pin',$1,true)")
        .bind(&target)
        .execute(&mut *db)
        .await?;
    let room =
        sqlx::query_scalar::<_, String>("select room_id::text from private.history_pin_target")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    // Keep the same profile/role/room/member order as message sends, then
    // serialize room capacity and lock the visible target before changing it.
    for lock in [
        "select id from private.history_write_profile for share",
        "select role from private.history_write_roles order by role for share",
        "select id from private.history_write_room for share",
        "select room_id from private.history_write_member for share",
    ] {
        if sqlx::query(lock).fetch_all(&mut *db).await?.is_empty() {
            return Err(DENIED);
        }
    }
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('topic-message-pins:'||$1::text,0))",
    )
    .bind(room)
    .execute(&mut *db)
    .await?;
    let generation: i64 =
        sqlx::query_scalar("select pin_generation from private.history_write_message for update")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let exists = sqlx::query("select message_id from private.history_write_pin")
        .fetch_optional(&mut *db)
        .await?
        .is_some();
    if exists == p.p_pinned {
        return Ok(Value::Null);
    }
    let event = if p.p_pinned {
        let count = sqlx::query("select present from private.history_pin_facts limit 50")
            .fetch_all(&mut *db)
            .await?
            .len();
        if count >= 50 {
            return Err(ReadError::TooLarge);
        }
        sqlx::query("insert into private.history_write_pin(message_id) values($1::text::uuid)")
            .bind(&target)
            .execute(&mut *db)
            .await?;
        "chat.message_pinned"
    } else {
        sqlx::query("delete from private.history_write_pin where message_id=$1::text::uuid returning message_id").bind(&target).fetch_optional(&mut *db).await?.ok_or(ReadError::Conflict)?;
        "chat.message_unpinned"
    };
    let effect = crate::invoice_repository::chat_effects::Mutation::Pin;
    let next = generation.checked_add(1).ok_or(ReadError::Conflict)?;
    effect.begin(db, &target).await?;
    sqlx::query("update private.history_write_message set pin_generation=$2 where id=$1::text::uuid and pin_generation=$3 returning id")
        .bind(&target).bind(next).bind(generation).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    effect.finish(db).await?;
    sqlx::query("insert into private.history_write_audit(actor_id,action,resource_id,details) values(auth.uid(),$1,$2::text::uuid,'{}'::jsonb)").bind(event).bind(target).execute(db).await?;
    Ok(Value::Null)
}
