//! Signed file grants only. The gateway still verifies bytes and controls
//! downloads. Service-only storage lookups are never routed here.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, nested::call, parse_uuid_bytes,
    period::bounded, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row, postgres::PgRow};
mod reports;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 ACCESS_FILES_ROUTES,AccessFilesRequest,access_files;
 Course(Course),"course_document_access",false,course;
 Request(Brief),"client_request_document_access",false,brief;
 Chat(Chat),"course_chat_attachment_access",true,chat;
 Retained(Retained),"retained_course_file_access",true,retained;
 Qualification(Proof),"qualification_evidence_access",false,qualification;
 Portfolio(Portfolio),"learning_portfolio_evidence_access",false,portfolio;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Course {
    p_kind: String,
    p_id: String,
    p_format: Option<String>,
    #[serde(default)]
    p_render_lines: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brief {
    p_request_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chat {
    p_message_id: String,
    p_version_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    p_organisation_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    p_reason: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Retained {
    p_organisation_id: String,
    p_run_id: String,
    p_file_kind: String,
    p_file_id: String,
    p_version_id: String,
    p_reason: String,
    p_record_access: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proof {
    p_evidence_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Portfolio {
    p_id: String,
    p_revision: i32,
    p_shared: bool,
    p_version_id: String,
}

fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
#[derive(Default)]
struct Keys<'a> {
    kind: &'a str,
    version: Option<&'a str>,
    org: Option<&'a str>,
    run: Option<&'a str>,
    revision: Option<i32>,
}
async fn bind(db: &mut PgConnection, key: &str, p: Keys<'_>) -> Result<()> {
    sqlx::query("select set_config('luminovia.access_id',$1,true),set_config('luminovia.access_kind',$2,true),
 set_config('luminovia.access_version',$3,true),set_config('luminovia.access_org',$4,true),
 set_config('luminovia.access_run',$5,true),set_config('luminovia.access_revision',$6,true)")
 .bind(id(key)?).bind(p.kind).bind(p.version.map(id).transpose()?.unwrap_or_default())
 .bind(p.org.map(id).transpose()?.unwrap_or_default()).bind(p.run.map(id).transpose()?.unwrap_or_default())
 .bind(p.revision.map(|v|v.to_string()).unwrap_or_default()).execute(db).await?;
    Ok(())
}
fn text<'a>(r: &'a PgRow, k: &str) -> Result<&'a str> {
    Ok(r.try_get(k)?)
}
fn metadata(r: &PgRow) -> Result<Value> {
    Ok(
        json!({"version_id":text(r,"version_id")?,"name":text(r,"original_name")?,"mime_type":text(r,"mime_type")?,
 "size_bytes":r.try_get::<i64,_>("size_bytes")?,"sha256":text(r,"sha256")?}),
    )
}
async fn document(db: &mut PgConnection, sql: &'static str) -> Result<Value> {
    let row = sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    if row.try_get::<Option<&str>, _>("id")?.is_none() {
        return Ok(Value::Null);
    }
    Ok(
        json!({"id":text(&row,"id")?,"document_id":text(&row,"document_id")?,"object_path":text(&row,"object_path")?,
 "name":text(&row,"original_name")?,"mime_type":text(&row,"mime_type")?,"sha256":row.try_get::<Option<&str>,_>("sha256")?}),
    )
}
async fn course(db: &mut PgConnection, p: Course) -> Result<Value> {
    let kind = p.p_kind.as_str();
    if p.p_format.as_deref().is_some_and(|format| format != "csv") {
        return Err(BAD);
    }
    let csv = p.p_format.as_deref() == Some("csv");
    if p.p_render_lines
        && (csv || !matches!(kind, "attendance" | "attendance_session" | "completion"))
    {
        return Err(BAD);
    }
    if csv && !matches!(kind, "attendance" | "attendance_session") {
        return Err(BAD);
    }
    if !matches!(
        kind,
        "resource"
            | "exam"
            | "completion"
            | "attendance"
            | "attendance_session"
            | "attendance_evidence"
    ) {
        return Err(BAD);
    }
    bind(
        db,
        &p.p_id,
        Keys {
            kind,
            ..Keys::default()
        },
    )
    .await?;
    let internal = sqlx::query_scalar::<_, bool>("select internal from private.access_file_keys")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let mut result=match kind{
 "resource"=>document(db,"select id::text,document_id::text,original_name,object_path,mime_type,sha256 from private.access_file_material").await,
 "exam"=>{
    use super::exams::window;
    window::bind(db,window::Source::File).await?;
    document(db,"select id::text,document_id::text,original_name,object_path,mime_type,sha256 from private.access_file_exam").await
 },
 "attendance_evidence" if !internal=>document(db,"select id::text,document_id::text,original_name,object_path,mime_type,sha256 from private.access_file_scan").await,
 "completion"=>reports::completion(db,internal).await,
 "attendance"=>reports::attendance(db,internal,csv).await,
 "attendance_session" if internal=>reports::attendance(db,true,csv).await,
 _ if internal=>Err(BAD),
 _=>Err(DENIED)
 }?;
    if p.p_render_lines {
        let lines = crate::document_lines::course(&result, kind == "completion").ok_or(INVALID)?;
        result["render_lines"] = Value::Array(lines.into_iter().map(Value::String).collect());
    }
    Ok(result)
}
async fn brief(db: &mut PgConnection, p: Brief) -> Result<Value> {
    bind(
        db,
        &p.p_request_id,
        Keys {
            version: Some(&p.p_version_id),
            ..Keys::default()
        },
    )
    .await?;
    document(db,"select id::text,document_id::text,original_name,object_path,mime_type,sha256 from private.access_file_request").await
}
async fn qualification(db: &mut PgConnection, p: Proof) -> Result<Value> {
    let row=sqlx::query("select e.id::text,e.user_id::text,e.version_id::text,e.document_id::text,e.original_name,e.sha256,e.created_at::text
 from private.skill_proofs e join private.skill_choices c using(user_id,topic_id) where e.id=$1::text::uuid")
 .bind(id(&p.p_evidence_id)?).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(
        json!({"id":text(&row,"id")?,"user_id":text(&row,"user_id")?,"version_id":text(&row,"version_id")?,
 "document_id":text(&row,"document_id")?,"name":text(&row,"original_name")?,"sha256":text(&row,"sha256")?,
 "created_at":instant(text(&row,"created_at")?)?}),
    )
}
async fn portfolio(db: &mut PgConnection, p: Portfolio) -> Result<Value> {
    bind(
        db,
        &p.p_id,
        Keys {
            kind: if p.p_shared { "shared" } else { "own" },
            version: Some(&p.p_version_id),
            revision: Some(p.p_revision),
            ..Keys::default()
        },
    )
    .await?;
    let row=sqlx::query("select version_id::text,original_name,mime_type,size_bytes::bigint,sha256 from private.access_file_portfolio")
 .fetch_optional(db).await?.ok_or(DENIED)?;
    metadata(&row)
}
async fn audit(db: &mut PgConnection, action: &str, run: &str, details: Value) -> Result<()> {
    let n = sqlx::query(crate::admin_activity::ACCESS_FILE_AUDIT)
        .bind(action)
        .bind(run)
        .bind(details.to_string())
        .execute(db)
        .await?
        .rows_affected();
    if n != 1 {
        return Err(DENIED);
    }
    Ok(())
}
fn purpose(raw: &str) -> Option<&str> {
    let value = raw.trim_matches(' ');
    ((8..=300).contains(&value.chars().count()) && !value.contains('\0')).then_some(value)
}
async fn chat(db: &mut PgConnection, p: Chat) -> Result<Value> {
    let inspection = match (p.p_organisation_id.as_deref(), p.p_reason.as_deref()) {
        (Some(_), Some(reason)) => Some(purpose(reason).ok_or(DENIED)?),
        (None, None) => None,
        _ => return Err(DENIED),
    };
    bind(
        db,
        &p.p_message_id,
        Keys {
            version: Some(&p.p_version_id),
            org: p.p_organisation_id.as_deref(),
            ..Keys::default()
        },
    )
    .await?;
    let row=sqlx::query("select version_id::text,original_name,mime_type,size_bytes::bigint,sha256,object_path,run_id::text,organisation_id::text from private.access_file_chat")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let mut result = metadata(&row)?;
    result["object_path"] = json!(text(&row, "object_path")?);
    if let Some(reason) = inspection {
        audit(
            db,
            "course.chat_inspected",
            text(&row, "run_id")?,
            json!({"organisation_id":text(&row,"organisation_id")?,
 "purpose":reason,"message_id":id(&p.p_message_id)?,"attachment_version_id":result["version_id"]}),
        )
        .await?;
    }
    Ok(result)
}
async fn retained(db: &mut PgConnection, p: Retained) -> Result<Value> {
    bind(
        db,
        &p.p_file_id,
        Keys {
            kind: &p.p_file_kind,
            version: Some(&p.p_version_id),
            org: Some(&p.p_organisation_id),
            run: Some(&p.p_run_id),
            revision: None,
        },
    )
    .await?;
    for query in [
        "select id from private.access_file_lock_actor for share",
        "select user_id from private.access_file_lock_role for share",
        "select id from private.access_file_lock_company for share",
        "select id from private.access_file_lock_run for share",
    ] {
        sqlx::query(query)
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    let reason = purpose(&p.p_reason).ok_or(BAD)?;
    let row=sqlx::query("select version_id::text,original_name,mime_type,size_bytes::bigint,sha256,run_id::text from private.access_file_retained")
 .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    let result = metadata(&row)?;
    if p.p_record_access {
        audit(db,"course.retained_file_download_authorized",text(&row,"run_id")?,json!({"organisation_id":id(&p.p_organisation_id)?,
 "purpose":reason,"file_kind":p.p_file_kind,"file_id":id(&p.p_file_id)?,"version_id":result["version_id"]})).await?;
    }
    Ok(result)
}
