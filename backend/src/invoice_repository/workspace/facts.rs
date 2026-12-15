//! Course and card presentation is derived here. The reader only returns
//! fields the current identity may see, including for the full projection.
use super::*;
use crate::invoice_repository::links;

pub(in crate::invoice_repository) async fn course(
    db: &mut PgConnection,
    academy_write: bool,
) -> Result<Value> {
    let source = if academy_write {
        &projection::ACADEMY
    } else {
        &projection::COURSE
    };
    let mut course = timed(db, source).await?;
    if !flag(&course, "disclosed") {
        course["venue"] = json!("");
    }
    Ok(course)
}

pub(super) async fn timed(db: &mut PgConnection, source: &projection::Shape) -> Result<Value> {
    let mut course = source.one(db).await?;
    if course.is_null() {
        return Err(DENIED);
    }
    let mut bounds = sqlx::query_as::<_, (String, String)>(
        "select starts_at::text,ends_at::text from private.ws_course_times",
    )
    .fetch(db);
    let mut first = None;
    let mut last = None;
    while let Some(row) = std::future::poll_fn(|cx| bounds.as_mut().poll_next(cx)).await {
        let (start, end) = row?;
        let begin = super::super::period::stamp(&start)?;
        let finish = super::super::period::stamp(&end)?;
        if first.as_ref().is_none_or(|(t, _)| begin < *t) {
            first = Some((begin, start))
        }
        if last.as_ref().is_none_or(|(t, _)| finish > *t) {
            last = Some((finish, end))
        }
    }
    course["ended"] = json!(
        last.as_ref()
            .is_some_and(|(t, _)| *t < jiff::Timestamp::now())
    );
    course["starts_at"] = schedule_time(first)?;
    course["ends_at"] = schedule_time(last)?;
    Ok(course)
}

// Select one of two fixed statement shapes. Compact requests neither read
// nor serialize the long course description and syllabus.
pub(super) fn catalogue(compact: bool) -> &'static projection::Shape {
    if compact {
        &projection::CARDS
    } else {
        &projection::CATALOGUE
    }
}

pub(super) fn reachable(contact: &Value) -> bool {
    links::reachable(
        contact["name"].as_str().unwrap_or_default(),
        contact["email"].as_str().unwrap_or_default(),
        contact["phone"].as_str().unwrap_or_default(),
    )
}

// Enrollment cards and actual attendance writes must agree at both edges.
pub(super) fn check_in_window(
    now: jiff::Timestamp,
    start: jiff::Timestamp,
    end: jiff::Timestamp,
) -> bool {
    const GRACE_MICROS: i64 = 15 * 60 * 1_000_000;
    (start.as_microsecond() - GRACE_MICROS..=end.as_microsecond() + GRACE_MICROS)
        .contains(&now.as_microsecond())
}
