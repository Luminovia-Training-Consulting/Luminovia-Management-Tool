use super::*;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetChatTopicMessagePinInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Change {
    p_message_id: String,
    p_pinned: bool,
}
pub(super) async fn list(db: &mut PgConnection, p: Room) -> Result<Value> {
    if !scope(db, &p.p_room_id).await?.topic {
        return Err(DENIED);
    }
    let rows = dao::pins(db).await?;
    Ok(Value::Array(
        projection::reveal(rows, projection::pin).await?,
    ))
}
pub(super) async fn set(db: &mut PgConnection, p: Change) -> Result<Value> {
    let target = id(&p.p_message_id)?;
    local_context!(&mut *db, "history_pin" => &target).await?;
    let room = crate::invoice_repository::projection_dao::history_pin_target()
        .scalar_optional::<String>(&mut *db)
        .await?
        .ok_or(DENIED)?;
    // Keep the same profile/role/room/member order as message sends, then
    // serialize room capacity and lock the visible target before changing it.
    dao::lock_pinner(db).await?;
    crate::invoice_repository::context_dao::Lock::key(format!("topic-message-pins:{}", room))
        .acquire(&mut *db)
        .await?;
    let generation: i64 = crate::invoice_repository::projection_dao::history_write_message()
        .scalar_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let exists = crate::invoice_repository::row_dao::history_write_pin()
        .optional(&mut *db)
        .await?
        .is_some();
    if exists == p.p_pinned {
        return Ok(Value::Null);
    }
    let event = if p.p_pinned {
        if dao::pin_limit(db).await? {
            return Err(ReadError::TooLarge);
        }
        crate::invoice_repository::insert_dao::history_write_pin(&mut *db, &target).await?;
        "chat.message_pinned"
    } else {
        crate::invoice_repository::mutation_dao::delete_history_write_pin(&mut *db, &target)
            .await?
            .ok_or(ReadError::Conflict)?;
        "chat.message_unpinned"
    };
    let effect = crate::invoice_repository::chat_effects::Mutation::Pin;
    let next = generation.checked_add(1).ok_or(ReadError::Conflict)?;
    effect.begin(db, &target).await?;
    crate::invoice_repository::mutation_dao::update_history_write_message(
        &mut *db, &target, next, generation,
    )
    .await?
    .ok_or(DENIED)?;
    effect.finish(db).await?;
    crate::invoice_repository::journal_dao::history_write_audit(db, event, &target).await?;
    Ok(Value::Null)
}
