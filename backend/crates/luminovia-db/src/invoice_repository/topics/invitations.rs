use super::*;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "InviteTopicMemberInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Invite {
    p_room_id: String,
    p_invitee_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RevokeTopicInvitationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Revoke {
    p_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "RespondTopicInvitationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Response {
    p_id: String,
    p_accept: bool,
}

pub(super) async fn inbox(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let rows = dao::inbox(db, LIMIT).await?;
    let mut out = Vec::new();
    for (id, room, title, name, at) in bounded(rows)? {
        out.push(json!({"id":id,"room_id":room,"title":title,"inviter_name":name,"created_at":instant(&at)?}));
    }
    Ok(Value::Array(out))
}

pub(super) async fn sent(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    dao::owner(db, &room).await?;
    let rows = dao::sent(db, &room, LIMIT).await?;
    let mut out = Vec::new();
    for (id, user, name, at) in bounded(rows)? {
        out.push(json!({"id":id,"invitee_id":user,"invitee_name":name,"created_at":instant(&at)?}));
    }
    Ok(Value::Array(out))
}

pub(super) async fn invite(db: &mut PgConnection, p: Invite) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let peer = id(&p.p_invitee_id)?;
    let me = actor(db).await?.0;
    if peer == me {
        return Err(BAD);
    }
    people(db, &[me, peer.clone()]).await?;
    owner(db, &room).await?;
    dao::invite_target(db, &peer).await?;
    if dao::member(db, &room, &peer).await? {
        return Err(BAD);
    }
    if dao::full(db, &room, &peer).await? {
        return Err(ReadError::TooLarge);
    }
    let prior = dao::prior(db, &room, &peer).await?;
    let action_at = jiff::Timestamp::now().to_string();
    let key = match prior {
        Some((key, true, status)) if status == "pending" => key,
        Some((key, _, _)) => dao::renew(
            db,
            &key,
            &crate::invoice_repository::request_keys::fresh()?,
            &action_at,
        )
        .await?
        .ok_or(CONFLICT)?,
        None => dao::create(db, &room, &peer, &action_at).await?,
    };
    Ok(json!(key))
}

pub(super) async fn revoke(db: &mut PgConnection, p: Revoke) -> Result<Value> {
    let key = id(&p.p_id)?;
    let room = dao::revoke_room(db, &key).await?.ok_or(DENIED)?;
    owner(db, &room).await?;
    let action_at = jiff::Timestamp::now().to_string();
    if !dao::revoke(db, &key, &room, &action_at).await? && !dao::revoked(db, &key, &room).await? {
        return Err(CONFLICT);
    }
    Ok(Value::Null)
}

pub(super) async fn respond(db: &mut PgConnection, p: Response) -> Result<Value> {
    let key = id(&p.p_id)?;
    let (room, inviter) = dao::answer_context(db, &key).await?.ok_or(DENIED)?;
    let me = actor(db).await?.0;
    people(db, &[me, inviter.clone()]).await?;
    crate::invoice_repository::row_dao::topics_write_offered(&room)
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let status = dao::answer_status(db, &key, &room, &inviter)
        .await?
        .ok_or(DENIED)?;
    match (status.as_str(), p.p_accept) {
        ("rejected", false) => return Ok(json!(room)),
        ("accepted", true) => {
            if !dao::joined(db, &room).await? {
                return Err(DENIED);
            }
            return Ok(json!(room));
        }
        ("pending", _) => {}
        _ => return Err(DENIED),
    }
    let action_at = jiff::Timestamp::now().to_string();
    if p.p_accept {
        dao::join(db, &room, &action_at).await?;
    }
    let status = if p.p_accept { "accepted" } else { "rejected" };
    if !dao::answer(db, &key, status, &action_at).await? {
        return Err(CONFLICT);
    }
    if p.p_accept
        && let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(&room)
    {
        let payload = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(json!(room))
}
