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
        crate::invoice_repository::row_dao::path_lock_identity()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    Ok(a)
}
async fn lock(db: &mut PgConnection) -> Result<()> {
    if text(&actor(db).await?, "edition")? == "internal" {
        crate::invoice_repository::row_dao::path_lock_platform()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::path_enrol_org()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::path_enrol_profile()
        .drain(&mut *db)
        .await?;
    sqlx::query("select user_id from private.path_enrol_role order by user_id,role for share")
        .fetch_all(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::path_enrol_placement()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::path_lock_client()
        .drain(&mut *db)
        .await?;
    crate::invoice_repository::row_dao::paths_person()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
async fn target(db: &mut PgConnection, course: &str) -> Result<()> {
    local_context!(db, "path_course" => course).await?;
    Ok(())
}
pub(super) async fn enrol(db: &mut PgConnection, q: Enrol) -> Result<Value> {
    let pid = id(&q.p_program_id)?;
    let person = id(&q.p_user_id)?;
    write_actor(db).await?;
    scope(db, &pid, "", &person).await?;
    crate::invoice_repository::row_dao::path_write_program_on_id_update()
        .optional(&mut *db)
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
    if crate::invoice_repository::row_dao::paths_members(&person)
        .optional(&mut *db)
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
    crate::invoice_repository::row_dao::path_enrol_program()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let program = selected(db).await?;
    scope(db, &pid, &text(&program, "organisation_id")?, &person).await?;
    target(db, &course).await?;
    crate::invoice_repository::row_dao::path_enrol_run()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    lock(db).await?;
    crate::invoice_repository::row_dao::path_enrol_receipts()
        .drain(&mut *db)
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
    crate::invoice_repository::journal_dao::PATH_ENROL_AUDIT
        .record(db, action, key, &data)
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
        let state = crate::invoice_repository::participants::membership_state(
            db,
            &room,
            crate::invoice_repository::participants::MembershipSource::PathwayEnrolment,
        )
        .await?;
        let active = state.active;
        // Preserve an existing manual grant only while the previous membership is live.
        let live = active == Some(true);
        if let Some((manual, unknown)) =
            crate::invoice_repository::participants::preserve_origin(live, state.origin)
        {
            sqlx::query("update private.path_enrol_origins set assignment=true,manual=$2,unknown=$3 where room_id=$1::text::uuid").bind(&room).bind(manual).bind(unknown).execute(&mut *db).await?;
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
