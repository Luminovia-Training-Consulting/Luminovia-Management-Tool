use super::{DENIED, Result, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CourseRoom {
    p_run_id: Option<String>,
}

async fn lock(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

pub(super) async fn open(db: &mut PgConnection, input: CourseRoom) -> Result<Value> {
    let course = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    target(db, "luminovia.academy_course", &course).await?;
    let scope = sqlx::query("select edition,premium,title from private.academy_chat_course")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    // Check before looking up the room. Creating the first room and reopening
    // an existing one require the same entitlement.
    if scope.try_get::<Option<bool>, _>("premium")? != Some(true) {
        return Err(DENIED);
    }
    let internal = scope.try_get::<&str, _>("edition")? == "internal";
    if internal {
        lock(
            db,
            "select id from private.academy_chat_open_run for no key update",
        )
        .await?;
        lock(
            db,
            "select enabled from private.academy_chat_open_platform for share",
        )
        .await?;
        lock(
            db,
            "select id from private.academy_chat_open_organisation for share",
        )
        .await?;
        lock(
            db,
            "select organisation_id from private.academy_chat_open_premium for share",
        )
        .await?;
    } else {
        lock(
            db,
            "select installation_id from private.academy_chat_open_installation for share",
        )
        .await?;
    }
    let actor: String =
        sqlx::query_scalar("select id::text from private.academy_chat_open_actor for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    lock(
        db,
        "select id from private.academy_chat_open_run for no key update",
    )
    .await?;
    lock(
        db,
        "select id from private.academy_chat_open_organisation for share",
    )
    .await?;
    sqlx::query("select pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended('participant-course:'||$1,0))")
        .bind(&course).execute(&mut *db).await?;
    let current: Option<String> =
        sqlx::query_scalar("select id::text from private.academy_chat_open_room for update")
            .fetch_optional(&mut *db)
            .await?;
    if let Some(room) = current {
        let member: bool = sqlx::query_scalar(
            "select exists(select from private.academy_chat_open_members where user_id=auth.uid() and removed_at is null)",
        ).fetch_one(&mut *db).await?;
        return member.then_some(json!(room)).ok_or(DENIED);
    }

    let title: String = scope
        .try_get::<&str, _>("title")?
        .chars()
        .take(120)
        .collect();
    let room: String = sqlx::query_scalar(
        "insert into private.academy_chat_open_room(kind,title,owner_id,course_run_id)
         values('participant_course',$1,auth.uid(),$2::text::uuid) returning id::text",
    )
    .bind(title)
    .bind(&course)
    .fetch_one(&mut *db)
    .await?;
    seed_room(db, &room, &actor).await?;
    sqlx::query(crate::admin_activity::ACADEMY_CHAT_OPEN_AUDIT)
        .bind(&room)
        .bind(json!({"run_id":course}).to_string())
        .execute(db)
        .await?;
    Ok(json!(room))
}

// Keep one snapshot across all batches. The scoped seed view returns distinct
// IDs. The creator can also be enrolled and must then retain both origins.
async fn seed_room(db: &mut PgConnection, room: &str, actor: &str) -> Result<()> {
    sqlx::query(
        "declare academy_chat_seed_cursor no scroll cursor for
        select user_id::text from private.academy_chat_seed order by user_id",
    )
    .persistent(false)
    .execute(&mut *db)
    .await?;
    let mut creator_enrolled = false;
    loop {
        let batch: Vec<String> =
            sqlx::query_scalar("fetch forward 256 from academy_chat_seed_cursor")
                .persistent(false)
                .fetch_all(&mut *db)
                .await?;
        if !batch.is_empty() {
            creator_enrolled |= batch.iter().any(|id| id == actor);
            add_members(db, room, actor, &batch, true).await?;
        }
        if batch.len() < 256 {
            break;
        }
    }
    sqlx::query("close academy_chat_seed_cursor")
        .persistent(false)
        .execute(&mut *db)
        .await?;
    if !creator_enrolled {
        add_members(db, room, actor, &[actor.to_owned()], false).await?;
    }
    Ok(())
}

async fn add_members(
    db: &mut PgConnection,
    room: &str,
    actor: &str,
    ids: &[String],
    assigned: bool,
) -> Result<()> {
    let manual: Vec<bool> = ids.iter().map(|id| id == actor).collect();
    let inserted = sqlx::query(
        "insert into private.academy_chat_open_members(room_id,user_id)
       select $1::text::uuid,u from unnest($2::text[]::uuid[]) x(u)",
    )
    .bind(room)
    .bind(ids)
    .execute(&mut *db)
    .await?;
    if inserted.rows_affected() != ids.len() as u64 {
        return Err(DENIED);
    }
    let origins = sqlx::query(
        "insert into private.academy_chat_open_origins(room_id,user_id,manual,assignment)
       select $1::text::uuid,u,m,$4::boolean from unnest($2::text[]::uuid[],$3::boolean[]) x(u,m)",
    )
    .bind(room)
    .bind(ids)
    .bind(manual)
    .bind(assigned)
    .execute(db)
    .await?;
    if origins.rows_affected() != ids.len() as u64 {
        return Err(DENIED);
    }
    Ok(())
}
