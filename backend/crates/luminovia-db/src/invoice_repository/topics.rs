//! Internal topic groups. Invitations are capabilities for one recipient,
//! and are revalidated against current ownership under the group lock.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::bounded, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod dao;
pub(crate) mod groups;
pub(crate) mod invitations;

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;

super::api_routes::api_routes! {
 TOPICS_ROUTES,TopicsRequest,topics;
 Mode(Room),"topic_invitation_only",false,mode;
 SetMode(Mode),"set_topic_invitation_only",true,set_mode;
 Leave(Room),"leave_topic_group",true,leave;
 Transfer(Transfer),"transfer_topic_group_owner",true,transfer;
 Inbox(Empty),"topic_invitation_inbox",false,invitations::inbox;
 Sent(Room),"topic_invitation_sent",false,invitations::sent;
 Invite(invitations::Invite),"invite_topic_member",true,invitations::invite;
 Revoke(invitations::Revoke),"revoke_topic_invitation",true,invitations::revoke;
 Respond(invitations::Response),"respond_topic_invitation",true,invitations::respond;
 Restricted(groups::Restricted),"create_invitation_only_topic",true,groups::restricted;
 Create(groups::Create),"create_chat_group",true,groups::create;
 Member(groups::Member),"manage_chat_member",true,groups::manage;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TopicsEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TopicsRoomInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Room {
    p_room_id: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetTopicInvitationOnlyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Mode {
    p_room_id: String,
    p_expected: bool,
    p_enabled: bool,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TransferTopicGroupOwnerInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Transfer {
    p_room_id: String,
    p_new_owner_id: String,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn actor(db: &mut PgConnection) -> Result<(String, bool, bool)> {
    dao::actor(db).await?.ok_or(DENIED)
}

async fn people(db: &mut PgConnection, ids: &[String]) -> Result<()> {
    local_context!(&mut *db, "topic_people" => format!("{{{}}}", ids.join(","))).await?;
    crate::invoice_repository::row_dao::topics_write_people()
        .drain(&mut *db)
        .await?;
    dao::lock_roles(db).await
}

async fn target(db: &mut PgConnection, value: &str) -> Result<()> {
    local_context!(db, "topic_target" => value).await?;
    Ok(())
}

async fn audit(db: &mut PgConnection, room: &str, action: &str, details: Value) -> Result<Value> {
    local_context!(&mut *db, "topic_room" => room).await?;
    crate::invoice_repository::journal_dao::TOPICS_WRITE_LOG
        .record(db, action, room, &details)
        .await?;
    Ok(Value::Null)
}

async fn lock(db: &mut PgConnection, room: &str) -> Result<(String, Option<String>, bool)> {
    dao::room(db, room).await?.ok_or(DENIED)
}

async fn owner(db: &mut PgConnection, room: &str) -> Result<bool> {
    let (kind, owner, mode) = lock(db, room).await?;
    if kind != "topic" || owner.as_deref() != Some(actor(db).await?.0.as_str()) {
        return Err(DENIED);
    }
    Ok(mode)
}

async fn mode(db: &mut PgConnection, p: Room) -> Result<Value> {
    let enabled = dao::mode(db, &id(&p.p_room_id)?).await?.ok_or(DENIED)?;
    Ok(json!(enabled))
}

async fn set_mode(db: &mut PgConnection, p: Mode) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let user = actor(db).await?.0;
    people(db, &[user]).await?;
    if owner(db, &room).await? != p.p_expected {
        return Err(CONFLICT);
    }
    if !dao::set_mode(db, &room, p.p_enabled).await? {
        return Err(DENIED);
    }
    audit(
        db,
        &room,
        "chat.invitation_mode_changed",
        json!({"invitation_only":p.p_enabled}),
    )
    .await?;
    Ok(json!(p.p_enabled))
}

async fn transfer(db: &mut PgConnection, p: Transfer) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let user = id(&p.p_new_owner_id)?;
    let me = actor(db).await?.0;
    if user == me {
        return Err(BAD);
    }
    people(db, &[me, user.clone()]).await?;
    owner(db, &room).await?;
    target(db, &user).await?;
    if !dao::eligible(db, &room, &user).await? {
        return Err(BAD);
    }
    if !dao::transfer(db, &room, &user).await? {
        return Err(DENIED);
    }
    let result = audit(
        db,
        &room,
        "chat.owner_transferred",
        json!({"new_owner_id":user}),
    )
    .await?;
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(&room) {
        let payload = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(result)
}

async fn leave(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let me = actor(db).await?.0;
    people(db, std::slice::from_ref(&me)).await?;
    let (kind, owner, _) = lock(db, &room).await?;
    if kind != "topic" {
        return Err(DENIED);
    }
    if owner.as_deref() == Some(me.as_str()) {
        return Err(BAD);
    }
    let action_time = jiff::Timestamp::now().to_string();
    if !dao::leave(db, &room, action_time).await? {
        return Err(DENIED);
    }
    let result = audit(db, &room, "chat.member_left", json!({})).await?;
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(&room)
        && let Ok(user_id) = luminovia_domain::identifiers::uuid_lower(&me)
    {
        let member_event = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &member_event).await?;
        let revoked =
            json!({"kind":"chat_revoked","room_id":room_id,"user_id":user_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &revoked).await?;
    }
    Ok(result)
}
