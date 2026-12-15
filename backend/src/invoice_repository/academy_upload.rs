//! Authenticated metadata reservations only. The files service remains
//! responsible for byte validation and publishing a scan result.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
    reservations,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod allocation;
mod status;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
const PDF: &str = "application/pdf";
super::api_routes::api_routes! {
 ACADEMY_UPLOAD_ROUTES,AcademyUploadRequest,academy_upload;
 Material(allocation::Material),"reserve_academy_course_material",true,allocation::material;
 Paper(allocation::Exam),"reserve_academy_student_exam_pdf",true,allocation::paper;
 Key(allocation::Exam),"reserve_academy_answer_key_pdf",true,allocation::key;
 Register(allocation::Register),"reserve_academy_attendance_pdf",true,allocation::register;
 Chat(allocation::Chat),"reserve_academy_course_chat_file",true,allocation::chat;
 MaterialStatus(status::Material),"academy_course_material_status",false,status::material;
 RegisterStatus(status::Register),"academy_attendance_upload_status",false,status::register;
 ChatStatus(status::Chat),"course_chat_upload_status",false,status::chat;
 Logo(Version),"check_academy_logo_write",true,logo;
 Icon(Version),"check_academy_pwa_icon_write",true,icon;
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    p_expected_version: i32,
    #[serde(default)]
    p_include_actor: bool,
}
async fn actor(db: &mut PgConnection) -> Result<String> {
    sqlx::query("select singleton from private.academy_upload_lock_installation for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let profile =
        sqlx::query_scalar("select id::text from private.academy_upload_lock_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    sqlx::query("select role from private.academy_upload_lock_roles order by role for share")
        .execute(db)
        .await?;
    Ok(profile)
}
async fn branding(db: &mut PgConnection, input: Version, icon: bool) -> Result<Value> {
    let profile = actor(db).await?;
    let expected = input.p_expected_version;
    let expires: String = sqlx::query_scalar("select expires_at::text from private.academy_actor where admin and administrator and operational").fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if jiff::Timestamp::now() >= super::period::stamp(&expires)? {
        return Err(DENIED);
    }
    if expected < 0 {
        return Err(BAD);
    }
    let sql = if icon {
        "select version::int from private.academy_upload_lock_icon"
    } else {
        "select version::int from private.academy_upload_lock_logo"
    };
    let current: Option<i32> = sqlx::query_scalar(sql).fetch_optional(db).await?;
    if current != Some(expected) {
        return Err(STALE);
    }
    Ok(if input.p_include_actor {
        Value::String(profile)
    } else {
        Value::Null
    })
}
async fn logo(db: &mut PgConnection, p: Version) -> Result<Value> {
    branding(db, p, false).await
}
async fn icon(db: &mut PgConnection, p: Version) -> Result<Value> {
    branding(db, p, true).await
}

async fn select(db: &mut PgConnection, target: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.academy_upload_target',$1,true)")
        .bind(id(target)?)
        .execute(db)
        .await?;
    Ok(())
}
