//! Company integration persistence for the trusted worker only. The HTTP
//! adapter enforces the route, method, Origin ban, input size and Bearer syntax,
//! and hashes the hexadecimal secret before calling these functions. Never
//! expose these inputs as public RPCs or send a credential or digest to logs.
//! Use a fresh transaction, SET LOCAL ROLE service_role, pass the installation
//! from worker configuration and commit every Ok response, including conflicts,
//! so authenticated unsuccessful operations still count against the key.
pub mod http;
use super::{
    ReadError, arguments,
    period::{stamp, utc},
};
use crate::company_integration::{is_participant_id, is_uuid};
#[path = "../enrolment_sql.rs"]
mod enrolment_sql;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Postgres, Row, Transaction};

type Result<T> = std::result::Result<T, ReadError>;
fn status(s: &str) -> Value {
    json!({"status":s})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    p_id: String,
    p_secret_hash: String,
    p_limit: Option<i32>,
    p_after: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    p_id: String,
    p_secret_hash: String,
    p_course_id: Option<String>,
    p_participant_id: Option<String>,
    p_action: Option<String>,
}
struct Key<'a> {
    id: &'a str,
    hash: &'a str,
    purpose: &'static str,
    course: Option<&'a str>,
    person: Option<&'a str>,
}
enum Access {
    Granted { internal: bool },
    Denied,
    Limited,
}
async fn lock(db: &mut PgConnection, query: &'static str) -> Result<bool> {
    Ok(sqlx::query(query).fetch_optional(db).await?.is_some())
}
async fn authorize(db: &mut PgConnection, installation: &str, k: Key<'_>) -> Result<Access> {
    if !is_uuid(installation)
        || !is_uuid(k.id)
        || k.hash.len() != 64
        || !k
            .hash
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
    {
        return Ok(Access::Denied);
    }
    let proof = format!("{:x}", Sha256::digest(k.hash.as_bytes()));
    sqlx::query("select set_config('luminovia.ciw_installation',$1,true),set_config('luminovia.ciw_key',$2,true),
        set_config('luminovia.ciw_proof',$3,true),set_config('luminovia.ciw_purpose',$4,true),
        set_config('luminovia.ciw_run',$5,true),set_config('luminovia.ciw_person',$6,true),
        set_config('luminovia.ciw_used','',true),set_config('TimeZone','UTC',true)")
        .bind(installation).bind(k.id).bind(proof).bind(k.purpose).bind(k.course.unwrap_or_default())
        .bind(k.person.unwrap_or_default()).execute(&mut *db).await?;
    let Some(edition) =
        sqlx::query_scalar::<_, String>("select edition::text from private.ciw_identity for share")
            .fetch_optional(&mut *db)
            .await?
    else {
        return Ok(Access::Denied);
    };
    let internal = edition == "internal";
    // Rotation locks the organisation first. Take the key lock in the same order.
    if !lock(db, "select id from private.ciw_company for share").await? {
        return Ok(Access::Denied);
    }
    let Some(row) = sqlx::query(
        "select window_requests::integer,window_started_at::text from private.ciw_key for update",
    )
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(Access::Denied);
    };
    // Sample after acquiring the key lock. Both the guarded update and the
    // subsequent scope read recheck key validity without a clock-only query.
    let now = super::period::calendar_precision(jiff::Timestamp::now())?;
    let start = row
        .try_get::<Option<&str>, _>("window_started_at")?
        .map(stamp)
        .transpose()?;
    let (start, count) = match start {
        Some(s) if now.as_microsecond() - s.as_microsecond() < 60_000_000 => {
            (s, row.try_get::<i32, _>("window_requests")?)
        }
        _ => (now, 0),
    };
    if count >= 60 {
        return Ok(Access::Limited);
    }
    if count < 0 {
        return Err(ReadError::Invalid);
    }
    let used = utc(now);
    let updated=sqlx::query("update private.ciw_key set window_started_at=$1::text::timestamptz,window_requests=$2,last_used_at=$3::text::timestamptz")
        .bind(utc(start)).bind(count+1).bind(&used).execute(&mut *db).await?;
    if updated.rows_affected() != 1 {
        return Ok(Access::Denied);
    }
    sqlx::query("select set_config('luminovia.ciw_used',$1,true)")
        .bind(used)
        .execute(db)
        .await?;
    Ok(Access::Granted { internal })
}
pub async fn integration_course_index(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let s: Index = arguments(body).ok_or(ReadError::BadRequest)?;
    let Some(limit @ 1..=50) = s.p_limit else {
        return Ok(status("denied"));
    };
    if s.p_after.as_deref().is_some_and(|c| !is_uuid(c)) {
        return Ok(status("denied"));
    }
    let key = Key {
        id: &s.p_id,
        hash: &s.p_secret_hash,
        purpose: "course-index",
        course: None,
        person: None,
    };
    match authorize(tx, installation, key).await? {
        Access::Denied => return Ok(status("denied")),
        Access::Limited => return Ok(status("rate_limited")),
        Access::Granted { .. } => {}
    }
    let rows=sqlx::query("select id::text,title,time_zone from private.ciw_index c where ($1::text is null or c.id>$1::text::uuid) order by c.id limit $2")
        .bind(s.p_after).bind(limit+1).fetch_all(&mut **tx).await?;
    if !lock(tx, "select id from private.ciw_scope").await? {
        return Ok(status("denied"));
    }
    let more = rows.len() > limit as usize;
    let mut items = Vec::new();
    for row in rows.into_iter().take(limit as usize) {
        items.push(json!({"id":row.try_get::<&str,_>("id")?,"title":row.try_get::<&str,_>("title")?,"time_zone":row.try_get::<&str,_>("time_zone")?}));
    }
    let next = if more {
        items.last().and_then(|v| v.get("id"))
    } else {
        None
    };
    Ok(json!({"status":"ok","items":items,"next_cursor":next}))
}
pub async fn integration_course_operation(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    body: &[u8],
) -> Result<Value> {
    let s: Operation = arguments(body).ok_or(ReadError::BadRequest)?;
    let Some(course) = s.p_course_id.as_deref().filter(|v| is_uuid(v)) else {
        return Ok(status("invalid_request"));
    };
    let person = s.p_participant_id.as_deref();
    let purpose = match (s.p_action.as_deref(), person) {
        (Some("report"), None) => "course-report",
        (Some("enrol"), Some(p)) if is_participant_id(p) => "course-enrolment",
        _ => return Ok(status("invalid_request")),
    };
    let key = Key {
        id: &s.p_id,
        hash: &s.p_secret_hash,
        purpose,
        course: Some(course),
        person,
    };
    let db = &mut **tx;
    let internal = match authorize(db, installation, key).await? {
        Access::Denied => return Ok(status("denied")),
        Access::Limited => return Ok(status("rate_limited")),
        Access::Granted { internal } => internal,
    };
    if !lock(db, "select id from private.ciw_run for update").await?
        || (internal
            && (!lock(db, "select singleton from private.ciw_platform for share").await?
                || !lock(
                    db,
                    "select organisation_id from private.ciw_premium for share",
                )
                .await?))
    {
        return Ok(status("not_found"));
    }
    let Some(person) = person else {
        return report(db, course).await;
    };
    enrol(db, course, person, &s.p_id).await
}
async fn report(db: &mut PgConnection, course: &str) -> Result<Value> {
    // Read one snapshot and count in Rust without fetching participant IDs.
    let rows:Vec<String>=sqlx::query_scalar("select 'session'::text from private.ciw_sessions union all select status::text from private.ciw_report")
        .fetch_all(&mut *db).await?;
    if !lock(db, "select course from private.ciw_access").await? {
        return Ok(status("denied"));
    }
    let (mut sessions, mut enrolled, mut completed) = (0usize, 0usize, 0usize);
    for kind in rows {
        match kind.as_str() {
            "session" => sessions += 1,
            "enrolled" => enrolled += 1,
            "completed" => completed += 1,
            _ => return Err(ReadError::Invalid),
        }
    }
    Ok(
        json!({"status":"ok","course_id":course,"session_count":sessions,"enrolled_count":enrolled,"completed_count":completed}),
    )
}
async fn enrol(db: &mut PgConnection, course: &str, person: &str, key: &str) -> Result<Value> {
    for query in [
        "select id from private.ciw_profile for share",
        "select user_id from private.ciw_role for share",
        "select user_id from private.ciw_membership for share",
    ] {
        if !lock(db, query).await? {
            return Ok(status("not_found"));
        }
    }
    let previous: Option<String> =
        sqlx::query_scalar("select status::text from private.ciw_prior for update")
            .fetch_optional(&mut *db)
            .await?;
    match previous.as_deref() {
        // Do not reopen a removed or completed registration on a retry.
        Some("enrolled") => {}
        Some(_) => return Ok(status("conflict")),
        None => {
            let mut savepoint = db.begin().await?;
            match super::academy_capacity::Writer::Integration
                .check(&mut savepoint, "enrolled")
                .await
            {
                Err(
                    ReadError::AcademyCourseUnpublished | ReadError::AcademyCourseCapacityReached,
                ) => {
                    savepoint.rollback().await?;
                    return Ok(status("conflict"));
                }
                result => result?,
            }
            match create(&mut savepoint, key).await {
                Ok(()) => savepoint.commit().await?,
                Err(e)
                    if e.as_database_error().and_then(|e| e.code()).as_deref() == Some("PT409") =>
                {
                    savepoint.rollback().await?;
                    return Ok(status("conflict"));
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(json!({"status":"ok","course_id":course,"participant_id":person}))
}
type WriteResult = std::result::Result<(), sqlx::Error>;
fn changed(rows: sqlx::postgres::PgQueryResult) -> WriteResult {
    if rows.rows_affected() == 1 {
        Ok(())
    } else {
        Err(sqlx::Error::RowNotFound)
    }
}
async fn create(db: &mut PgConnection, key: &str) -> WriteResult {
    let (course, user, actor): (String, String, String) =
        sqlx::query_as("select course::text,user_id::text,issued_by::text from private.ciw_target")
            .fetch_one(&mut *db)
            .await?;
    changed(
        sqlx::query(enrolment_sql::INTEGRATION_ENROL)
            .bind(&course)
            .bind(&user)
            .bind(&actor)
            .bind(crate::invoice_repository::period::write_time())
            .execute(&mut *db)
            .await?,
    )?;
    super::academy_capacity::finish(db).await?;
    let details =
        json!({"status":"enrolled","previous":null,"user_id":user,"integration_key_id":key});
    changed(
        sqlx::query(crate::admin_activity::INTEGRATION)
            .bind(actor)
            .bind(course)
            .bind(details.to_string())
            .execute(&mut *db)
            .await?,
    )?;
    let rooms: Vec<String> =
        sqlx::query_scalar("select id::text from private.ciw_rooms r order by r.id for update")
            .fetch_all(&mut *db)
            .await?;
    for room in rooms {
        grant(db, &room, &user).await?;
    }
    // Expiration during room synchronisation must roll back the registration.
    sqlx::query("select course_run_id from private.ciw_enrol")
        .fetch_one(db)
        .await?;
    Ok(())
}
async fn grant(db: &mut PgConnection, room: &str, user: &str) -> WriteResult {
    // Match enrolments::chat's assignment provenance. A live manual grant
    // survives enrolment. A reactivated member starts with assignment only.
    let member:Option<bool>=sqlx::query_scalar("select removed_at is null from private.ciw_members where room_id=$1::text::uuid for update")
        .bind(room).fetch_optional(&mut *db).await?;
    let prior: Option<(bool, bool)> = sqlx::query_as(
        "select manual,unknown from private.ciw_origins where room_id=$1::text::uuid for update",
    )
    .bind(room)
    .fetch_optional(&mut *db)
    .await?;
    let live = member == Some(true);
    if let Some((manual, unknown)) = prior {
        changed(sqlx::query("update private.ciw_origins set assignment=true,manual=$2,unknown=$3 where room_id=$1::text::uuid")
            .bind(room).bind(live&&manual).bind(live&&unknown).execute(&mut *db).await?)?;
    } else {
        changed(sqlx::query("insert into private.ciw_origins(room_id,user_id,assignment,unknown) values($1::text::uuid,$2::text::uuid,true,$3)")
            .bind(room).bind(user).bind(live).execute(&mut *db).await?)?;
    }
    if member.is_some() {
        changed(sqlx::query("update private.ciw_members set joined_at=$2::text::timestamptz,removed_at=null where room_id=$1::text::uuid")
            .bind(room).bind(jiff::Timestamp::now().to_string()).execute(db).await?)
    } else {
        changed(sqlx::query("insert into private.ciw_members(room_id,user_id) values($1::text::uuid,$2::text::uuid)")
            .bind(room).bind(user).execute(db).await?)
    }
}
