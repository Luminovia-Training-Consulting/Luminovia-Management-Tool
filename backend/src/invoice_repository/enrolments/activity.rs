use super::*;
// Fetch past discarded creation/visibility audit records until the latest
// hundred eligible events have been found. Only opaque IDs and dates leave.
pub(super) async fn timeline(db: &mut PgConnection, q: Run) -> Result<Value> {
    let ctx = Context::load(db, &q.p_run_id).await?;
    if !ctx.staff {
        return Err(DENIED);
    }
    let mut events = Vec::new();
    let mut offset = 0i64;
    while events.len() < 100 {
        let page=sqlx::query("select id::text,created_at::text,action,created::text,milestone::text from private.enrol_events e order by e.created_at desc,e.id desc limit 128 offset $1")
 .bind(offset).fetch_all(&mut *db).await?;
        let more = page.len() == 128;
        for r in page {
            let kind = match text(&r, "action")?.as_str() {
                "course.run.saved" if r.try_get::<Option<&str>, _>("created")? != Some("true") => {
                    "updated"
                }
                "course.run.duplicated" => "copied",
                "course.visibility.changed" => match r.try_get::<Option<&str>, _>("milestone")? {
                    Some("null") => continue,
                    Some("\"archived\"") => "archived",
                    Some("\"restored\"") => "restored",
                    Some("\"published\"") => "published",
                    Some("\"unpublished\"") => "unpublished",
                    _ => "visibility",
                },
                "course.class.changed" => "class",
                "course.series.pattern_changed" => "series_pattern",
                "academy.course.schedule_updated" => "schedule",
                "academy.course.published" => "published",
                "academy.course.capacity_updated" => "capacity",
                "confirmed" | "academy.instructor.assigned" => "instructor_confirmed",
                "cancelled" | "academy.instructor.released" => "instructor_released",
                _ => continue,
            };
            events.push(
                json!({"id":text(&r,"id")?,"kind":kind,"at":instant(&text(&r,"created_at")?)?}),
            );
            if events.len() == 100 {
                break;
            }
        }
        if !more {
            break;
        }
        offset += 128;
    }
    events.reverse();
    Ok(Value::Array(events))
}
pub(super) async fn destinations(db: &mut PgConnection, q: Run) -> Result<Value> {
    let ctx = Context::load(db, &q.p_run_id).await?;
    if !ctx.internal {
        return Err(DENIED);
    }
    ctx.content()?;
    let (company, name): (String, String) =
        sqlx::query_as("select organisation_id::text,name from private.enrol_premium")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let teachers: Vec<(String, String)> = sqlx::query_as(
        "select id::text,display_name from private.enrol_instructors t order by display_name,t.id",
    )
    .fetch_all(&mut *db)
    .await?;
    let jobs: Vec<(String, String)> =
        sqlx::query_as("select id::text,title from private.enrol_jobs j order by title,j.id")
            .fetch_all(&mut *db)
            .await?;
    let rooms: Vec<(String, Option<String>)> =
        sqlx::query_as("select id::text,title from private.enrol_rooms r order by title,r.id")
            .fetch_all(db)
            .await?;
    Ok(json!({"organisation":{"id":company,"name":name},
 "lecturers":teachers.into_iter().map(|(id,name)|json!({"id":id,"name":name})).collect::<Vec<_>>(),
 "jobs":jobs.into_iter().map(|(id,title)|json!({"id":id,"title":title})).collect::<Vec<_>>(),
 "rooms":rooms.into_iter().map(|(id,name)|json!({"id":id,"name":name})).collect::<Vec<_>>()}))
}
