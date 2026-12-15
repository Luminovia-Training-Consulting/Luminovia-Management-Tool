use super::*;
use crate::invoice_repository::enrolment_pins;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Enrol {
    p_program_id: String,
    p_user_id: String,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Start {
    p_program_id: String,
    p_course_id: String,
}

pub(super) async fn write_actor(db: &mut PgConnection) -> Result<PgRow> {
    let a = actor(db).await?;
    if !flag(&a, "writable")? {
        return Err(DENIED);
    }
    if text(&a, "edition")? != "internal" {
        sqlx::query("select singleton from private.path_lock_identity for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(a)
}
async fn lock(db: &mut PgConnection) -> Result<()> {
    if text(&actor(db).await?, "edition")? == "internal" {
        sqlx::query("select singleton from private.path_lock_platform for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.path_enrol_org for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select id from private.path_enrol_profile order by id for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select user_id from private.path_enrol_role order by user_id,role for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select user_id from private.path_enrol_placement for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select organisation_id from private.path_lock_client for share")
        .fetch_all(&mut *db)
        .await?;
    sqlx::query("select id from private.paths_person")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn target(db: &mut PgConnection, course: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.path_course',$1,true)")
        .bind(course)
        .execute(db)
        .await?;
    Ok(())
}
pub(super) async fn enrol(db: &mut PgConnection, q: Enrol) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    let person = id(&q.p_user_id)?;
    write_actor(db).await?;
    scope(db, &pid, "", &person).await?;
    sqlx::query("select id from private.path_write_program for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let program = selected(db).await?;
    if flag(&program, "archived")? {
        return Err(STALE);
    }
    scope(db, &pid, &text(&program, "organisation_id")?, &person).await?;
    let courses = edit::steps(db).await?;
    let locked=sqlx::query("select id from private.path_lock_run where id in(select course_id from private.paths_steps) order by id for update").fetch_all(&mut *db).await?;
    if courses.len() != locked.len() {
        return Err(STALE);
    }
    lock(db).await?;
    if !flag(&selected(db).await?, "manager")? {
        return Err(DENIED);
    }
    if sqlx::query("select user_id from private.paths_members where user_id=$1::text::uuid")
        .bind(&person)
        .fetch_optional(&mut *db)
        .await?
        .is_some()
    {
        return Ok(Value::Null);
    }
    if q.p_expected_version != program.try_get::<i32, _>("version")? {
        return Err(STALE);
    }
    let first = courses
        .iter()
        .find(|(pos, _)| *pos == 1)
        .and_then(|(_, key)| key.as_deref())
        .ok_or(INVALID)?;
    target(db, first).await?;
    activate(db, first, &person).await?;
    sqlx::query(crate::invoice_repository::business_activity::CREATED_PATH_ENROL_MEMBERS)
        .bind(&pid)
        .bind(&person)
        .execute(&mut *db)
        .await?;
    audit(
        db,
        "learning.program.enrolled",
        &pid,
        json!({"user_id":person}),
    )
    .await?;
    Ok(Value::Null)
}
pub(super) async fn start(db: &mut PgConnection, q: Start) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    let course = id(&q.p_course_id)?;
    let person = text(&write_actor(db).await?, "id")?;
    scope(db, &pid, "", &person).await?;
    sqlx::query("select id from private.path_enrol_program for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let program = selected(db).await?;
    scope(db, &pid, &text(&program, "organisation_id")?, &person).await?;
    target(db, &course).await?;
    sqlx::query("select id from private.path_enrol_run for update")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    lock(db).await?;
    sqlx::query("select run_id from private.path_enrol_receipts order by run_id for share")
        .fetch_all(&mut *db)
        .await?;
    let def = curriculum(db).await?;
    let reports = progress::read(db, &program, &def, std::slice::from_ref(&person)).await?;
    let steps = reports
        .get(&person)
        .and_then(|r| r["steps"].as_array())
        .ok_or(INVALID)?;
    match steps
        .iter()
        .find(|s| s["course_id"] == course)
        .and_then(|s| s["state"].as_str())
    {
        Some("in_progress" | "completed") => {}
        Some("ready") => activate(db, &course, &person).await?,
        _ => return Err(STALE),
    }
    Ok(Value::Null)
}
async fn audit(db: &mut PgConnection, action: &str, key: &str, data: Value) -> Result<()> {
    sqlx::query(crate::admin_activity::PATH_ENROL_AUDIT)
        .bind(action)
        .bind(key)
        .bind(data.to_string())
        .execute(db)
        .await?;
    Ok(())
}
async fn activate(db: &mut PgConnection, course: &str, person: &str) -> Result<()> {
    let old: Option<String> =
        sqlx::query_scalar("select status::text from private.path_enrol_courses for update")
            .fetch_optional(&mut *db)
            .await?;
    match old.as_deref() {
        Some("enrolled" | "completed") => return Ok(()),
        Some(_) => return Err(STALE),
        None => {}
    }
    let (content, policy) = enrolment_pins::on_insert(db, course, person, "enrolled").await?;
    let milestone = crate::invoice_repository::course_hooks::Milestone::Enrolment
        .arm(db, true)
        .await?;
    sqlx::query(crate::invoice_repository::business_activity::CREATED_PATH_ENROL_COURSES)
        .bind(course)
        .bind(person)
        .bind(content)
        .bind(policy)
        .bind(crate::invoice_repository::period::write_time())
        .execute(&mut *db)
        .await?;
    crate::invoice_repository::academy_capacity::finish(db).await?;
    milestone.finish(db, course).await?;
    audit(
        db,
        "course.enrolment.changed",
        course,
        json!({"user_id":person,"previous":null,"status":"enrolled"}),
    )
    .await?;
    let rooms: Vec<String> =
        sqlx::query_scalar("select id::text from private.path_enrol_rooms order by id for update")
            .fetch_all(&mut *db)
            .await?;
    for room in rooms {
        let active:Option<bool>=sqlx::query_scalar("select removed_at is null from private.path_enrol_chat where room_id=$1::text::uuid for update").bind(&room).fetch_optional(&mut *db).await?;
        let flags:Option<(bool,bool)>=sqlx::query_as("select manual,unknown from private.path_enrol_origins where room_id=$1::text::uuid for update").bind(&room).fetch_optional(&mut *db).await?;
        // Preserve an existing manual grant only while the previous membership is live.
        let live = active == Some(true);
        if let Some((manual, unknown)) = flags {
            sqlx::query("update private.path_enrol_origins set assignment=true,manual=$2,unknown=$3 where room_id=$1::text::uuid").bind(&room).bind(live&&manual).bind(live&&unknown).execute(&mut *db).await?;
        } else {
            sqlx::query("insert into private.path_enrol_origins(room_id,user_id,assignment,unknown) values($1::text::uuid,$2::text::uuid,true,$3)").bind(&room).bind(person).bind(live).execute(&mut *db).await?;
        }
        if active.is_some() {
            let action_time = jiff::Timestamp::now().to_string();
            sqlx::query("update private.path_enrol_chat set removed_at=null,joined_at=$1::text::timestamptz where room_id=$2::text::uuid").bind(action_time).bind(&room).execute(&mut *db).await?;
        } else {
            sqlx::query("insert into private.path_enrol_chat(room_id,user_id) values($1::text::uuid,$2::text::uuid)").bind(&room).bind(person).execute(&mut *db).await?;
        }
    }
    Ok(())
}
