use super::{BAD, DENIED, Result, target, uuid};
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
    let mut session_count = 0i64;
    {
        let mut rows =
            sqlx::query("select 1 from private.academy_reporting_sessions").fetch(&mut *db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            row?;
            session_count += 1;
        }
    }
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
    let mut attendance: HashMap<String, Attendance> = HashMap::new();
    let mut completion: HashMap<String, bool> = HashMap::new();
    if !users.is_empty() {
        // Stream only the current page's marks. An explicit register mark
        // takes precedence over the attendance record's legacy state.
        {
            let mut rows = sqlx::query("select user_id::text,register_status,state from private.academy_reporting_attendance where user_id=any($1::text[]::uuid[])")
                .bind(&users).fetch(&mut *db);
            while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
                let row = row?;
                let user: String = row.try_get("user_id")?;
                let mark = row.try_get::<Option<&str>, _>("register_status")?;
                let legacy = row.try_get::<&str, _>("state")?;
                let stats = attendance.entry(user).or_default();
                match (mark, legacy) {
                    (Some("present"), _) | (None, "attended") => stats.present += 1,
                    (Some("absent"), _) | (None, "absent") => stats.absent += 1,
                    (Some("excused"), _) => stats.excused += 1,
                    _ => {}
                }
            }
        }
        let mut rows = sqlx::query(
            "select user_id::text,revoked_at is null issued from private.academy_reporting_completion
             where user_id=any($1::text[]::uuid[])",
        ).bind(&users).fetch(db);
        while let Some(row) = std::future::poll_fn(|cx| rows.as_mut().poll_next(cx)).await {
            let row = row?;
            let user: String = row.try_get("user_id")?;
            let issued: bool = row.try_get("issued")?;
            *completion.entry(user).or_default() |= issued;
        }
    }

    let people = people
        .iter()
        .zip(users.iter())
        .map(|(person, user)| {
            let marks = attendance.remove(*user).unwrap_or_default();
            let certificate = match completion.get(*user) {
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
