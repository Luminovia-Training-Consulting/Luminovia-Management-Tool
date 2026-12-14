//! Course and card presentation is derived here. The reader only returns
//! fields the current identity may see, including for the full projection.
use super::*;
use crate::invoice_repository::{links, period};

pub(in crate::invoice_repository) async fn course(
    db: &mut PgConnection,
    academy_write: bool,
) -> Result<Value> {
    let source = if academy_write {
        &projection::ACADEMY
    } else {
        &projection::COURSE
    };
    let row = sqlx::query(source.query)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    let mut course = source.build(&row)?;
    let observed: &str = row.try_get("observed")?;
    course["ended"] = json!(
        !course["ends_at"].is_null()
            && detail::time(&course["ends_at"])? < period::stamp(observed)?
    );
    if !flag(&course, "disclosed") {
        course["venue"] = json!("");
    }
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
