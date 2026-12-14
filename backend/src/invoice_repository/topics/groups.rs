use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Restricted {
    p_title: String,
    p_invitee_ids: Vec<String>,
}

#[derive(Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    Topic,
    ParticipantCourse,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    p_title: String,
    p_member_ids: Vec<String>,
    #[serde(default)]
    p_kind: Kind,
    p_job_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Member {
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
    let room: String = sqlx::query_scalar(
        "insert into private.topics_write_new(kind,title,course_run_id,owner_id,invitation_only)
 values($1,$2,$3::text::uuid,auth.uid(),$4) returning id::text",
    )
    .bind(kind)
    .bind(title)
    .bind(run)
    .bind(restricted)
    .fetch_one(&mut *db)
    .await?;
    sqlx::query("select set_config('luminovia.topic_room',$1,true)")
        .bind(&room)
        .execute(db)
        .await?;
    Ok(room)
}

async fn add(db: &mut PgConnection, room: &str, ids: &[String]) -> Result<()> {
    sqlx::query(
        "insert into private.topics_write_initial(room_id,user_id)
 select $1::text::uuid,x from unnest($2::text[]::uuid[]) x",
    )
    .bind(room)
    .bind(ids)
    .execute(db)
    .await?;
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
    let valid = sqlx::query_scalar::<_, String>(
        "select id::text from private.topics_candidates where staff order by id limit 102",
    )
    .fetch_all(&mut *db)
    .await?;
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
    sqlx::query("insert into private.topics_write_invite(room_id,inviter_id,invitee_id,status,created_at,decided_at)
 select $1::text::uuid,auth.uid(),x,'pending',$3::text::timestamptz,null from unnest($2::text[]::uuid[]) x where x<>auth.uid()")
 .bind(&room).bind(ids).bind(&action_at).execute(db).await?;
    Ok(json!(room))
}

async fn lock_course(db: &mut PgConnection, job: &str) -> Result<String> {
    let run:String=sqlx::query_scalar("select course_run_id::text from private.topics_courses where id=$1::text::uuid and course_run_id is not null")
 .bind(job).fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    sqlx::query("select set_config('luminovia.topic_run',$1,true)")
        .bind(&run)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.topics_write_runs for no key update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select enabled from private.topics_write_platform for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.topics_write_company for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select organisation_id from private.topics_write_premium for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('participant-course:'||$1,0))")
        .bind(&run)
        .execute(&mut *db)
        .await?;
    if sqlx::query("select id from private.topics_existing where course_run_id=$1::text::uuid")
        .bind(&run)
        .fetch_optional(db)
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
    let valid=sqlx::query_scalar::<_,String>("select id::text from private.topics_candidates where staff or ($1 and participant) order by id limit 102")
        .bind(run.is_some()).fetch_all(&mut *db).await?;
    if valid != manual {
        return Err(BAD);
    }
    let room = insert(db, title, run.as_deref(), false).await?;
    let mut members = manual.clone();
    let mut assigned = Vec::new();
    if let Some(key) = &run {
        assigned = bounded(
            sqlx::query_scalar::<_, String>(
                "select user_id::text from private.topics_roster where id=$1::text::uuid limit $2",
            )
            .bind(key)
            .bind(LIMIT)
            .fetch_all(&mut *db)
            .await?,
        )?;
        members.extend(assigned.iter().cloned());
        members.sort();
        members.dedup();
    }
    add(db, &room, &members).await?;
    audit(db,&room,"chat.group_created",json!({"kind":if run.is_some(){"participant_course"}else{"topic"},"member_count":manual.len()})).await?;
    if run.is_some() {
        // Preserve independent manual and assignment origins for overlapping members.
        sqlx::query("insert into private.topics_write_origins(room_id,user_id,manual,assignment,unknown)
 select $1::text::uuid,x,x=any($3::text[]::uuid[]),x=any($4::text[]::uuid[]),false from unnest($2::text[]::uuid[]) x")
 .bind(&room).bind(members).bind(manual).bind(assigned).execute(db).await?;
    }
    Ok(json!(room))
}

pub(super) async fn manage(db: &mut PgConnection, p: Member) -> Result<Value> {
    let room = id(&p.p_room_id)?;
    let user = id(&p.p_user_id)?;
    let (me, _, manager) = actor(db).await?;
    let (kind, owner): (String, Option<String>) = sqlx::query_as(
        "select kind,owner_id::text from private.topics_rooms where id=$1::text::uuid",
    )
    .bind(&room)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if owner.as_ref() != Some(&me) && (!manager || kind == "topic") {
        return Err(DENIED);
    }
    people(db, std::slice::from_ref(&user)).await?;
    target(db, &user).await?;
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(&user)
        .execute(&mut *db)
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
    if p.p_remove {
        if course && sqlx::query("select id from private.topics_grants where id=$1::text::uuid and user_id=$2::text::uuid")
 .bind(&room).bind(&user).fetch_optional(&mut *db).await?.is_some(){return Err(BAD);}
        sqlx::query(
            "update private.topics_write_members set removed_at=$3::text::timestamptz
 where room_id=$1::text::uuid and user_id=$2::text::uuid and removed_at is null",
        )
        .bind(&room)
        .bind(&user)
        .bind(&action_at)
        .execute(&mut *db)
        .await?;
    } else {
        sqlx::query("select id from private.topics_candidates where id=$1::text::uuid and (staff or ($2 and participant))")
 .bind(&user).bind(course).fetch_optional(&mut *db).await?.ok_or(BAD)?;
        let changed = sqlx::query(
            "update private.topics_write_members set removed_at=null,joined_at=$3::text::timestamptz
 where room_id=$1::text::uuid and user_id=$2::text::uuid",
        )
        .bind(&room)
        .bind(&user)
        .bind(&action_at)
        .execute(&mut *db)
        .await?;
        if changed.rows_affected() == 0 {
            sqlx::query("insert into private.topics_write_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)")
 .bind(&room).bind(&user).execute(&mut *db).await?;
        }
    }
    if course {
        let changed=sqlx::query("update private.topics_write_origins set manual=$3,unknown=false,assignment=assignment and $3
 where room_id=$1::text::uuid and user_id=$2::text::uuid")
 .bind(&room).bind(&user).bind(!p.p_remove).execute(&mut *db).await?;
        if changed.rows_affected() == 0 {
            sqlx::query("insert into private.topics_write_origins(room_id,user_id,manual,assignment,unknown)
 values($1::text::uuid,$2::text::uuid,$3,false,false)")
 .bind(&room).bind(&user).bind(!p.p_remove).execute(&mut *db).await?;
        }
    }
    audit(
        db,
        &room,
        if p.p_remove {
            "chat.member_removed"
        } else {
            "chat.member_added"
        },
        json!({"user_id":user}),
    )
    .await
}
