use super::{BAD, DENIED, INVALID, Result, target, uuid};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::HashMap;
mod dao;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "AcademyCourseParticipationReportInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_run_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_after_user_id: Option<String>,
    #[serde(default = "page_size")]
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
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
    dao::check_course(db).await?;
    let mut session_count = 0u64;
    let mut people = dao::people(db, after.as_deref(), size as u64 + 1).await?;
    let more = people.len() > size as usize;
    people.truncate(size as usize);
    let users: Vec<_> = people.iter().map(|p| p.user.as_str()).collect();
    let next = if more { users.last().copied() } else { None };
    // Borrow one key per participant from the page. A course can have
    // thousands of marks for that same identity.
    let mut attendance: HashMap<&str, Attendance> = users
        .iter()
        .map(|&id| (id, Attendance::default()))
        .collect();
    dao::visit_facts(db, &users, |row| {
        let Some(certificate) = row.try_get::<Option<bool>, _>("certificate")? else {
            session_count = session_count.checked_add(1).ok_or(INVALID)?;
            return Ok(());
        };
        let user: &str = row.try_get("user_id")?;
        let stats = attendance.get_mut(user).ok_or(INVALID)?;
        if certificate {
            let revoked = row.try_get::<Option<&str>, _>("revoked_at")?;
            *stats.issued.get_or_insert(false) |= revoked.is_none();
            return Ok(());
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
        Ok(())
    })
    .await?;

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
                "participant_id":person.participant,
                "name":person.name,
                "enrolment":person.status,
                "present":marks.present,
                "absent":marks.absent,
                "excused":marks.excused,
                "completion":certificate,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"course_id":id,"session_count":session_count,"rows":people,"next_after":next}))
}
