use super::*;

mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateInvitationOnlyTopicInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Restricted {
    p_title: String,
    p_invitee_ids: Vec<String>,
}

#[derive(Deserialize, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ChatGroupKind"))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    #[default]
    Topic,
    ParticipantCourse,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CreateChatGroupInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Create {
    p_title: String,
    p_member_ids: Vec<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<Kind>", optional))]
    p_kind: Kind,
    p_job_id: Option<String>,
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ManageChatMemberInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    p_room_id: String,
    p_user_id: String,
    p_remove: bool,
}

fn title(s: &str) -> Result<&str> {
    let text = s.trim_matches(' ');
    if text.contains('\0') || !(1..=160).contains(&text.chars().count()) {
        return Err(BAD);
    }
    Ok(text)
}

async fn insert(
    db: &mut PgConnection,
    title: &str,
    run: Option<&str>,
    restricted: bool,
) -> Result<String> {
    let kind = if run.is_some() {
        "participant_course"
    } else {
        "topic"
    };
    let room = dao::insert_room(db, kind, title, run, restricted).await?;
    local_context!(db, "topic_room" => &room).await?;
    Ok(room)
}

async fn add(db: &mut PgConnection, room: &str, ids: &[String]) -> Result<()> {
    dao::add_members(db, room, ids).await?;
    Ok(())
}

pub(super) async fn restricted(db: &mut PgConnection, p: Restricted) -> Result<Value> {
    let (me, staff, _) = actor(db).await?;
    if !staff {
        return Err(DENIED);
    }
    let title = title(&p.p_title)?;
    if p.p_invitee_ids.len() > 60 {
        return Err(BAD);
    }
    let mut ids = p
        .p_invitee_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    ids.push(me.clone());
    ids.sort();
    if ids.windows(2).any(|p| p[0] == p[1]) {
        return Err(BAD);
    }
    people(db, &ids).await?;
    let valid = dao::candidates(db, false).await?;
    if valid != ids {
        return Err(DENIED);
    }
    let room = insert(db, title, None, true).await?;
    add(db, &room, &[me]).await?;
    audit(
        db,
        &room,
        "chat.group_created",
        json!({"kind":"topic","member_count":1}),
    )
    .await?;
    let action_at = jiff::Timestamp::now().to_string();
    dao::invite(db, &room, &ids, &action_at).await?;
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(&room) {
        let payload = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(json!(room))
}

async fn lock_course(db: &mut PgConnection, job: &str) -> Result<String> {
    let run = dao::course_run(db, job).await?.ok_or(DENIED)?;
    local_context!(&mut *db, "topic_run" => &run).await?;
    crate::invoice_repository::row_dao::topics_write_runs()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::topics_write_platform()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::topics_write_company()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::topics_write_premium()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::context_dao::Lock::key(format!("participant-course:{}", run))
        .acquire(&mut *db)
        .await?;
    if crate::invoice_repository::row_dao::topics_existing(&run)
        .optional(db)
        .await?
        .is_some()
    {
        return Err(CONFLICT);
    }
    Ok(run)
}

pub(super) async fn create(db: &mut PgConnection, p: Create) -> Result<Value> {
    let title = title(&p.p_title)?;
    if p.p_member_ids.len() > 100 {
        return Err(BAD);
    }
    let (me, staff, manager) = actor(db).await?;
    let job = p.p_job_id.as_deref().map(id).transpose()?;
    let run = match p.p_kind {
        Kind::Topic if staff => None,
        Kind::ParticipantCourse if manager => {
            Some(lock_course(db, job.as_deref().ok_or(DENIED)?).await?)
        }
        _ => return Err(DENIED),
    };
    let mut manual = p
        .p_member_ids
        .iter()
        .map(|s| id(s))
        .collect::<Result<Vec<_>>>()?;
    manual.push(me);
    manual.sort();
    manual.dedup();
    people(db, &manual).await?;
    let valid = dao::candidates(db, run.is_some()).await?;
    if valid != manual {
        return Err(BAD);
    }
    let room = insert(db, title, run.as_deref(), false).await?;
    let mut members = manual.clone();
    let mut assigned = Vec::new();
    if let Some(key) = &run {
        assigned = bounded(dao::roster(db, key, LIMIT).await?)?;
        members.extend(assigned.iter().cloned());
        members.sort();
        members.dedup();
    }
    add(db, &room, &members).await?;
    audit(db,&room,"chat.group_created",json!({"kind":if run.is_some(){"participant_course"}else{"topic"},"member_count":manual.len()})).await?;
    if run.is_some() {
        // Preserve independent manual and assignment origins for overlapping members.
        dao::origins(db, &room, &members, &manual, &assigned).await?;
    }
    if let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(&room) {
        let payload = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &payload).await?;
    }
    Ok(json!(room))
}

pub(super) async fn manage(db: &mut PgConnection, p: Member) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let user = id(&p.p_user_id)?;
    let (me, _, manager) = actor(db).await?;
    let (kind, owner) = dao::room(db, &room).await?.ok_or(DENIED)?;
    if owner.as_ref() != Some(&me) && (!manager || kind == "topic") {
        return Err(DENIED);
    }
    people(db, std::slice::from_ref(&user)).await?;
    target(db, &user).await?;
    crate::invoice_repository::context_dao::Lock::key(&user)
        .acquire(&mut *db)
        .await?;
    let (kind, owner, restricted) = lock(db, &room).await?;
    if owner.as_ref() != Some(&me) && (!manager || kind == "topic") {
        return Err(DENIED);
    }
    if kind == "topic" && restricted && !p.p_remove {
        return Err(DENIED);
    }
    if owner.as_ref() == Some(&user) {
        return Err(BAD);
    }
    let course = kind == "participant_course";
    let action_at = jiff::Timestamp::now().to_string();
    let changed = if p.p_remove {
        if course && dao::member_exists(db, &room, &user).await? {
            return Err(BAD);
        }
        dao::manage_member(db, &room, &user, true, &action_at).await? > 0
    } else {
        if !dao::candidate(db, &user, course).await? {
            return Err(BAD);
        }
        if dao::manage_member(db, &room, &user, false, &action_at).await? == 0 {
            dao::insert_member(db, &room, &user).await?;
        }
        true
    };
    if course {
        dao::origin(db, &room, &user, !p.p_remove).await?;
    }
    let result = audit(
        db,
        &room,
        if p.p_remove {
            "chat.member_removed"
        } else {
            "chat.member_added"
        },
        json!({"user_id":user}),
    )
    .await?;
    if changed
        && let Ok(room_id) = luminovia_domain::identifiers::uuid_lower(&room)
        && let Ok(user_id) = luminovia_domain::identifiers::uuid_lower(&user)
    {
        let member_event = json!({"kind":"chat_member","room_id":room_id}).to_string();
        crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &member_event).await?;
        if p.p_remove {
            let revoked =
                json!({"kind":"chat_revoked","room_id":room_id,"user_id":user_id}).to_string();
            crate::storage::emit_pg_notify(&mut *db, "luminovia_portal_events", &revoked).await?;
        }
    }
    Ok(result)
}
