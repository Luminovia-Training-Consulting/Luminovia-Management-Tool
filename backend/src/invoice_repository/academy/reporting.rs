use super::{BAD, DENIED, INVALID, Result, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_run_id: Option<String>,
    p_after_user_id: Option<String>,
    #[serde(default = "page_size")]
    p_limit: Option<i32>,
}

fn page_size() -> Option<i32> {
    Some(100)
}

#[derive(Default)]
struct Attendance {
    present: i64,
    absent: i64,
    excused: i64,
    issued: Option<bool>,
}

pub(super) async fn participation(db: &mut PgConnection, input: Page) -> Result<Value> {
    let size = input.p_limit.filter(|n| (1..=200).contains(n)).ok_or(BAD)?;
    let id = uuid(input.p_run_id.as_deref().ok_or(DENIED)?)?;
    let after = input.p_after_user_id.as_deref().map(uuid).transpose()?;
    target(db, "luminovia.academy_course", &id).await?;
    sqlx::query("select id from private.academy_reporting_course")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let mut session_count = 0u64;
    let mut people = sqlx::query(
        "select p.user_id::text,p.status,p.display_name,p.luminovia_user_id::text
         from private.academy_reporting_people p
         where ($1::text is null or p.user_id>$1::text::uuid) order by p.user_id limit $2",
    )
    .bind(after)
    .bind(size + 1)
    .fetch_all(&mut *db)
    .await?;
    let more = people.len() > size as usize;
    people.truncate(size as usize);
    let users = people
        .iter()
        .map(|p| p.try_get::<&str, _>("user_id"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let next = if more { users.last().copied() } else { None };
    // Borrow one key per participant from the page. A course can have
    // thousands of marks for that same identity.
    let mut attendance: HashMap<&str, Attendance> = users
        .iter()
        .map(|&id| (id, Attendance::default()))
        .collect();
    {
        // Count anonymous session markers even on an empty page.
        // Stream all three fact types in a single snapshot. Never join attendance
        // to completion history: that would multiply all marks per reissue.
        let mut rows = sqlx::query(
            "select user_id::text,register_status::text,state::text,null::text as revoked_at,false as certificate
             from private.academy_reporting_attendance where user_id=any($1::text[]::uuid[])
             union all
             select user_id::text,null,null,revoked_at::text,true
             from private.academy_reporting_completion where user_id=any($1::text[]::uuid[])
             union all
             select null::text,null,null,null,null::boolean from private.academy_reporting_sessions",
        ).bind(&users).fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            let Some(certificate) = row.try_get::<Option<bool>, _>("certificate")? else {
                session_count = session_count.checked_add(1).ok_or(INVALID)?;
                continue;
            };
            let user: &str = row.try_get("user_id")?;
            let stats = attendance.get_mut(user).ok_or(INVALID)?;
            if certificate {
                let revoked = row.try_get::<Option<&str>, _>("revoked_at")?;
                *stats.issued.get_or_insert(false) |= revoked.is_none();
                continue;
            }
            // An explicit register mark takes precedence over legacy state.
            let mark = row.try_get::<Option<&str>, _>("register_status")?;
            let legacy = row.try_get::<&str, _>("state")?;
            match (mark, legacy) {
                (Some("present"), _) | (None, "attended") => stats.present += 1,
                (Some("absent"), _) | (None, "absent") => stats.absent += 1,
                (Some("excused"), _) => stats.excused += 1,
                _ => {}
            }
        }
    }

    let people = people
        .iter()
        .zip(users.iter())
        .map(|(person, user)| {
            let marks = attendance.get(*user).ok_or(INVALID)?;
            let certificate = match marks.issued {
                Some(true) => "issued",
                Some(false) => "revoked",
                None => "not_issued",
            };
            Ok(json!({
                "user_id":user,
                "participant_id":person.try_get::<Option<&str>,_>("luminovia_user_id")?,
                "name":person.try_get::<&str,_>("display_name")?,
                "enrolment":person.try_get::<&str,_>("status")?,
                "present":marks.present,
                "absent":marks.absent,
                "excused":marks.excused,
                "completion":certificate,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"course_id":id,"session_count":session_count,"rows":people,"next_after":next}))
}
