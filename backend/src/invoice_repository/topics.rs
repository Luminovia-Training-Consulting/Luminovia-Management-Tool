//! Internal topic groups. Invitations are capabilities for one recipient,
//! and are revalidated against current ownership under the group lock.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::bounded, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
mod groups;
mod invitations;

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
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    p_room_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mode {
    p_room_id: String,
    p_expected: bool,
    p_enabled: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Transfer {
    p_room_id: String,
    p_new_owner_id: String,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn actor(db: &mut PgConnection) -> Result<(String, bool, bool)> {
    sqlx::query_as("select id::text,staff,manager from private.topics_actor")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)
}

async fn people(db: &mut PgConnection, ids: &[String]) -> Result<()> {
    sqlx::query("select set_config('luminovia.topic_people',$1,true)")
        .bind(format!("{{{}}}", ids.join(",")))
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.topics_write_people order by id for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select user_id from private.topics_write_roles order by user_id,role for share")
        .execute(db)
        .await?;
    Ok(())
}

async fn target(db: &mut PgConnection, value: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.topic_target',$1,true)")
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

async fn audit(db: &mut PgConnection, room: &str, action: &str, details: Value) -> Result<Value> {
    sqlx::query("select set_config('luminovia.topic_room',$1,true)")
        .bind(room)
        .execute(&mut *db)
        .await?;
    sqlx::query(crate::admin_activity::TOPICS_WRITE_LOG)
        .bind(action)
        .bind(room)
        .bind(details.to_string())
        .execute(db)
        .await?;
    Ok(Value::Null)
}

async fn lock(db: &mut PgConnection, room: &str) -> Result<(String, Option<String>, bool)> {
    sqlx::query_as("select kind,owner_id::text,invitation_only from private.topics_write_rooms where id=$1::text::uuid for update")
 .bind(room).fetch_optional(db).await?.ok_or(DENIED)
}

async fn owner(db: &mut PgConnection, room: &str) -> Result<bool> {
    let (kind, owner, mode) = lock(db, room).await?;
    if kind != "topic" || owner.as_deref() != Some(actor(db).await?.0.as_str()) {
        return Err(DENIED);
    }
    Ok(mode)
}

async fn mode(db: &mut PgConnection, p: Room) -> Result<Value> {
    let enabled: bool = sqlx::query_scalar(
        "select invitation_only from private.topics_rooms where id=$1::text::uuid and kind='topic'",
    )
    .bind(id(&p.p_room_id)?)
    .fetch_optional(db)
    .await?
    .ok_or(DENIED)?;
    Ok(json!(enabled))
}

async fn set_mode(db: &mut PgConnection, p: Mode) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let user = actor(db).await?.0;
    people(db, &[user]).await?;
    if owner(db, &room).await? != p.p_expected {
        return Err(CONFLICT);
    }
    sqlx::query("update private.topics_write_mode set invitation_only=$2 where id=$1::text::uuid returning id")
 .bind(&room).bind(p.p_enabled).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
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
    sqlx::query("select user_id from private.messaging_members where room_id=$1::text::uuid and user_id=$2::text::uuid and active and (general_staff or management)")
 .bind(&room).bind(&user).fetch_optional(&mut *db).await?.ok_or(BAD)?;
    sqlx::query("update private.topics_write_transfer set owner_id=$2::text::uuid where id=$1::text::uuid and owner_id=auth.uid() returning id")
 .bind(&room).bind(&user).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    audit(
        db,
        &room,
        "chat.owner_transferred",
        json!({"new_owner_id":user}),
    )
    .await
}

async fn leave(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let me = actor(db).await?.0;
    people(db, std::slice::from_ref(&me)).await?;
    let (kind, owner, _) = lock(db, &room).await?;
    if kind != "topic" {
        return Err(DENIED);
    }
    if owner == Some(me) {
        return Err(BAD);
    }
    let action_time = jiff::Timestamp::now().to_string();
    sqlx::query(
        "update private.topics_write_leave set removed_at=$1::text::timestamptz
 where room_id=$2::text::uuid and removed_at is null returning user_id",
    )
    .bind(action_time)
    .bind(&room)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    audit(db, &room, "chat.member_left", json!({})).await
}
