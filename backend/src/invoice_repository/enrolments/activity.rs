use super::*;
// Fetch past discarded creation/visibility audit records until the latest
// hundred eligible events have been found. Only opaque IDs and dates leave.
pub(super) async fn timeline(db: &mut PgConnection, q: Run) -> Result<Value> {
    let ctx = Context::load(db, &q.p_run_id).await?;
    if !ctx.staff {
        return Err(DENIED);
    }
    let mut events = Vec::new();
    let mut offset = 0u64;
    while events.len() < 100 {
        let page = dao::events(db, offset).await?;
        let more = page.len() == dao::PAGE;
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
        offset += dao::PAGE as u64;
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
        crate::invoice_repository::projection_dao::enrol_premium()
            .record_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let teachers = dao::destinations(db, dao::Destination::Teachers).await?;
    let jobs = dao::destinations(db, dao::Destination::Jobs).await?;
    let rooms = dao::rooms(db).await?;
    Ok(json!({"organisation":{"id":company,"name":name},
 "lecturers":teachers.into_iter().map(|(id,name)|json!({"id":id,"name":name})).collect::<Vec<_>>(),
 "jobs":jobs.into_iter().map(|(id,title)|json!({"id":id,"title":title})).collect::<Vec<_>>(),
 "rooms":rooms.into_iter().map(|(id,name)|json!({"id":id,"name":name})).collect::<Vec<_>>()}))
}
