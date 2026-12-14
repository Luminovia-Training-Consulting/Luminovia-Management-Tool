use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Invite {
    p_room_id: String,
    p_invitee_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Revoke {
    p_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Response {
    p_id: String,
    p_accept: bool,
}

pub(super) async fn inbox(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let rows: Vec<(String,String,String,String,String)>=sqlx::query_as(
 "select id::text,room_id::text,title,display_name,created_at::text from private.topics_inbox i
 order by i.created_at desc,i.id limit $1").bind(LIMIT).fetch_all(db).await?;
    let mut out = Vec::new();
    for (id, room, title, name, at) in bounded(rows)? {
        out.push(json!({"id":id,"room_id":room,"title":title,"inviter_name":name,"created_at":instant(&at)?}));
    }
    Ok(Value::Array(out))
}

pub(super) async fn sent(db: &mut PgConnection, p: Room) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    sqlx::query("select id from private.topics_rooms where id=$1::text::uuid and kind='topic' and owner_id=auth.uid()")
 .bind(&room).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "select id::text,invitee_id::text,display_name,created_at::text from private.topics_sent i
 where room_id=$1::text::uuid order by i.created_at desc,i.id limit $2",
    )
    .bind(room)
    .bind(LIMIT)
    .fetch_all(db)
    .await?;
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
    sqlx::query("select id from private.topics_candidates where id=$1::text::uuid and staff")
        .bind(&peer)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if sqlx::query("select user_id from private.messaging_members where room_id=$1::text::uuid and user_id=$2::text::uuid")
 .bind(&room).bind(&peer).fetch_optional(&mut *db).await?.is_some(){return Err(BAD);}
    let pending = sqlx::query(
        "select id from private.topics_write_invite where room_id=$1::text::uuid
 and inviter_id=auth.uid() and invitee_id<>$2::text::uuid and status='pending' limit 60",
    )
    .bind(&room)
    .bind(&peer)
    .fetch_all(&mut *db)
    .await?;
    if pending.len() >= 60 {
        return Err(ReadError::TooLarge);
    }
    let prior: Option<(String, bool, String)> = sqlx::query_as(
        "select id::text,inviter_id=auth.uid(),status from private.topics_write_invite
 where room_id=$1::text::uuid and invitee_id=$2::text::uuid for update",
    )
    .bind(&room)
    .bind(&peer)
    .fetch_optional(&mut *db)
    .await?;
    let action_at = jiff::Timestamp::now().to_string();
    let key:String=match prior {
 Some((key,true,status)) if status=="pending"=>key,
 Some((key,_,_))=>sqlx::query_scalar("update private.topics_write_invite set id=$3::text::uuid,
 inviter_id=auth.uid(),status='pending',created_at=$2::text::timestamptz,decided_at=null
 where id=$1::text::uuid returning id::text").bind(key).bind(&action_at).bind(crate::invoice_repository::request_keys::fresh()?).fetch_optional(db).await?.ok_or(CONFLICT)?,
 None=>sqlx::query_scalar("insert into private.topics_write_invite(room_id,inviter_id,invitee_id,status,created_at,decided_at)
 values($1::text::uuid,auth.uid(),$2::text::uuid,'pending',$3::text::timestamptz,null) returning id::text")
 .bind(room).bind(peer).bind(&action_at).fetch_one(db).await?,
 };
    Ok(json!(key))
}

pub(super) async fn revoke(db: &mut PgConnection, p: Revoke) -> Result<Value> {
    let key = id(&p.p_id)?;
    let room: String = sqlx::query_scalar(
        "select room_id::text from private.topics_write_revoke where id=$1::text::uuid",
    )
    .bind(&key)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    owner(db, &room).await?;
    let action_at = jiff::Timestamp::now().to_string();
    let changed = sqlx::query(
        "update private.topics_write_revoke set status='revoked',decided_at=$3::text::timestamptz
 where id=$1::text::uuid and room_id=$2::text::uuid and status='pending'",
    )
    .bind(&key)
    .bind(&room)
    .bind(&action_at)
    .execute(&mut *db)
    .await?;
    if changed.rows_affected() == 0 {
        sqlx::query("select id from private.topics_write_revoke where id=$1::text::uuid and room_id=$2::text::uuid and status='revoked'")
 .bind(key).bind(room).fetch_optional(db).await?.ok_or(CONFLICT)?;
    }
    Ok(Value::Null)
}

pub(super) async fn respond(db: &mut PgConnection, p: Response) -> Result<Value> {
    let key = id(&p.p_id)?;
    let (room,inviter):(String,String)=sqlx::query_as("select room_id::text,inviter_id::text from private.topics_write_answer where id=$1::text::uuid")
 .bind(&key).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let me = actor(db).await?.0;
    people(db, &[me, inviter.clone()]).await?;
    sqlx::query("select id from private.topics_write_offered where id=$1::text::uuid for update")
        .bind(&room)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let status: String = sqlx::query_scalar(
        "select status from private.topics_write_answer where id=$1::text::uuid
 and room_id=$2::text::uuid and inviter_id=$3::text::uuid for update",
    )
    .bind(&key)
    .bind(&room)
    .bind(inviter)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    match (status.as_str(), p.p_accept) {
        ("rejected", false) => return Ok(json!(room)),
        ("accepted", true) => {
            sqlx::query("select room_id from private.topics_write_join where room_id=$1::text::uuid and removed_at is null")
 .bind(&room).fetch_optional(db).await?.ok_or(DENIED)?;
            return Ok(json!(room));
        }
        ("pending", _) => {}
        _ => return Err(DENIED),
    }
    let action_at = jiff::Timestamp::now().to_string();
    if p.p_accept {
        let changed = sqlx::query(
            "update private.topics_write_join set joined_at=$2::text::timestamptz,removed_at=null
 where room_id=$1::text::uuid",
        )
        .bind(&room)
        .bind(&action_at)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() == 0 {
            sqlx::query("insert into private.topics_write_join(room_id,user_id) values($1::text::uuid,auth.uid())")
 .bind(&room).execute(&mut *db).await?;
        }
    }
    sqlx::query("update private.topics_write_answer set status=$2,decided_at=$3::text::timestamptz where id=$1::text::uuid and status='pending' returning id")
 .bind(key).bind(if p.p_accept{"accepted"}else{"rejected"}).bind(&action_at).fetch_optional(db).await?.ok_or(CONFLICT)?;
    Ok(json!(room))
}
