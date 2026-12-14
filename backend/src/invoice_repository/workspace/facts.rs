//! Course and card presentation is derived here. The reader only returns
//! fields the current identity may see, including for the full projection.
use super::*;
use crate::invoice_repository::{links, period};

pub(in crate::invoice_repository) async fn course(
    db: &mut PgConnection,
    academy_write: bool,
) -> Result<Value> {
    let query = if academy_write {
        "select to_jsonb(c)::text,now()::text from private.ws_course_facts c
         where not internal and standard and writable"
    } else {
        "select to_jsonb(c)::text,now()::text from private.ws_course_facts c"
    };
    let (raw, observed) = sqlx::query_as::<_, (String, String)>(query)
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    let mut course = decode(raw)?;
    course["ended"] = json!(
        !course["ends_at"].is_null()
            && detail::time(&course["ends_at"])? < period::stamp(&observed)?
    );
    if !flag(&course, "disclosed") {
        course["venue"] = json!("");
    }
    Ok(course)
}

// Select one of two fixed statement shapes. Compact requests neither read
// nor serialize the long course description and syllabus.
pub(super) fn catalogue(compact: bool) -> &'static str {
    macro_rules! projection {
        ($extra:literal) => {
            concat!(
                "select to_jsonb(item)::text,statement_timestamp()::text from (
                 select c.id,c.title,c.time_zone,c.organisation_name,c.starts_at,c.ends_at,
                 c.instructor_names,c.premium",
                $extra,
                " from private.ws_catalogue_facts c
                 where ($2::text is null or (c.starts_at is null and ($1::text is not null or c.id>$2::text::uuid))
                 or c.starts_at<$1::text::timestamptz or (c.starts_at=$1::text::timestamptz and c.id>$2::text::uuid))
                 and ($3='' or strpos(lower(c.title),lower($3))>0 or strpos(lower(c.organisation_name),lower($3))>0
                 or exists(select from unnest(c.instructor_names) n where strpos(lower(n),lower($3))>0))
                 ) item order by item.starts_at desc nulls last,item.id limit $4"
            )
        };
    }
    if compact {
        projection!("")
    } else {
        projection!(",c.learner,c.description,c.syllabus,c.venue,c.delivery_type")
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
