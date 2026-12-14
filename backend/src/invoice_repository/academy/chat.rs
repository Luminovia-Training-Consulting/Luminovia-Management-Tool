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
    lock(
        db,
        "select id from private.academy_chat_open_actor for share",
    )
    .await?;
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
        if !scope
            .try_get::<Option<bool>, _>("premium")?
            .unwrap_or(false)
        {
            return Err(DENIED);
        }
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
    sqlx::query("insert into private.academy_chat_open_members(room_id,user_id)
        select $1::text::uuid,user_id from (select auth.uid() user_id union select user_id from private.academy_chat_seed) users")
        .bind(&room).execute(&mut *db).await?;
    sqlx::query(
        "insert into private.academy_chat_open_origins(room_id,user_id,manual,assignment)
        select $1::text::uuid,u.user_id,u.user_id=auth.uid(),
          exists(select from private.academy_chat_seed s where s.user_id=u.user_id)
        from (select auth.uid() user_id union select user_id from private.academy_chat_seed) u",
    )
    .bind(&room)
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "insert into private.academy_chat_open_audit(actor_id,action,resource_id,details)
        values(auth.uid(),'course.chat.opened',$1::text::uuid,$2::text::jsonb)",
    )
    .bind(&room)
    .bind(json!({"run_id":course}).to_string())
    .execute(db)
    .await?;
    Ok(json!(room))
}
