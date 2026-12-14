//! Course file reservations bind an immutable upload version and digest to
//! a specific run, and (where applicable) its published assignment revision.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, coursework, parse_uuid_bytes,
    period::stamp, reservations,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

mod submissions;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 PACKAGE_UPLOAD_ROUTES,PackageUploadRequest,package_upload;
 H5p(Package),"reserve_course_h5p_package",true,h5p;
 Scorm(Package),"reserve_course_scorm_package",true,scorm;
 H5pStatus(Status),"course_h5p_upload_status",false,status;
 ScormStatus(Status),"course_scorm_upload_status",false,status;
 Assignment(submissions::Assignment),"reserve_course_assignment_submission",true,submissions::assignment;
 Exam(submissions::File),"reserve_course_exam_submission",true,submissions::exam;
 Submit(submissions::File),"reserve_course_submission",true,submissions::ordinary;
 SubmissionStatus(Status),"course_submission_status",false,submissions::status;
 Access(submissions::Access),"course_submission_access",true,submissions::access;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    p_run_id: String,
    p_name: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Status {
    p_run_id: String,
    p_document_id: String,
    p_version_id: String,
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn parse(s: &str) -> Result<Value> {
    serde_json::from_str(s).map_err(|_| INVALID)
}
fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
async fn context(db: &mut PgConnection, run: &str, version: &str, client: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.materials_run',$1,true),set_config('luminovia.work_run',$1,true),set_config('luminovia.upload_version',$2,true),set_config('luminovia.upload_client',$3,true)")
 .bind(run).bind(version).bind(client).execute(db).await?;
    Ok(())
}
async fn require(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
async fn lock(db: &mut PgConnection, run: &str, client: &str, submission: bool) -> Result<()> {
    context(db, run, "", client).await?;
    let internal: bool = sqlx::query_scalar("select internal from private.upload_scope")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !internal {
        require(
            db,
            "select singleton from private.upload_lock_installation for share",
        )
        .await?
    }
    require(
        db,
        "select id from private.upload_lock_run for no key update",
    )
    .await?;
    require(db, "select id from private.upload_lock_company for share").await?;
    if internal {
        require(
            db,
            "select enabled from private.upload_lock_platform for share",
        )
        .await?;
        if submission {
            require(
                db,
                "select organisation_id from private.upload_lock_premium for share",
            )
            .await?
        }
    }
    require(db,if submission{"select id from private.upload_lock_account where email_confirmed_at is not null for share"}else{"select id from private.upload_lock_account for share"}).await?;
    require(db, "select id from private.upload_lock_profile for share").await?;
    sqlx::query("select user_id from private.upload_lock_roles order by role for share")
        .execute(&mut *db)
        .await?;
    if submission {
        require(
            db,
            "select user_id from private.upload_lock_members for share",
        )
        .await?;
        require(
            db,
            "select user_id from private.upload_lock_enrolled for share",
        )
        .await?;
    } else {
        sqlx::query("select user_id from private.upload_lock_client for share")
            .execute(&mut *db)
            .await?;
    }
    require(db, "select id from private.upload_scope").await
}
async fn h5p(db: &mut PgConnection, p: Package) -> Result<Value> {
    reserve(db, p, true).await
}
async fn scorm(db: &mut PgConnection, p: Package) -> Result<Value> {
    reserve(db, p, false).await
}
async fn reserve(db: &mut PgConnection, p: Package, h5p: bool) -> Result<Value> {
    let run = id(&p.p_run_id)?;
    let client = id(&p.p_client_id)?;
    lock(db, &run, &client, false).await?;
    if !(4..=10_485_760).contains(&p.p_size)
        || !valid_sha(&p.p_sha256)
        || !p
            .p_name
            .to_ascii_lowercase()
            .ends_with(if h5p { ".h5p" } else { ".zip" })
    {
        return Err(BAD);
    }
    let result = reservations::reserve_personal(
        db,
        &p.p_name,
        "application/zip",
        p.p_size,
        if h5p { "h5p_package" } else { "scorm_package" },
        &client,
    )
    .await?;
    let version = result["version_id"].as_str().ok_or(INVALID)?;
    context(db, &run, version, &client).await?;
    let bound: Option<(String, String, bool)> = sqlx::query_as(
        "select run_id::text,expected_sha256,withdrawn_at is not null from private.upload_packages",
    )
    .fetch_optional(&mut *db)
    .await?;
    if let Some((existing, sha, withdrawn)) = bound {
        if existing != run || sha != p.p_sha256 || withdrawn {
            return Err(CONFLICT);
        }
    } else {
        let insert = if h5p {
            "insert into private.upload_new_h5p(version_id,run_id,expected_sha256) values($1::text::uuid,$2::text::uuid,$3)"
        } else {
            "insert into private.upload_new_scorm(version_id,run_id,expected_sha256) values($1::text::uuid,$2::text::uuid,$3)"
        };
        sqlx::query(insert)
            .bind(version)
            .bind(run)
            .bind(p.p_sha256)
            .execute(db)
            .await?;
    }
    Ok(result)
}
async fn status(db: &mut PgConnection, p: Status) -> Result<Value> {
    context(db, &id(&p.p_run_id)?, &id(&p.p_version_id)?, "").await?;
    require(db, "select id from private.upload_scope").await?;
    let row:Option<(String,String)>=sqlx::query_as("select document::text,expected_sha256 from private.upload_package_status where id=$1::text::uuid").bind(id(&p.p_document_id)?).fetch_optional(db).await?;
    match row {
        Some((document, sha)) => Ok(json!({"document":parse(&document)?,"sha256":sha})),
        None => Ok(Value::Null),
    }
}
