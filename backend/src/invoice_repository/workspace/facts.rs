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
    course["ended"] = json!(
        !course["ends_at"].is_null() && detail::time(&course["ends_at"])? < jiff::Timestamp::now()
    );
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
