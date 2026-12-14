//! Authenticated status reads only. Scanner writes are worker-only.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod policy;
mod submission;
pub mod worker;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 LEARNING_SCAN_ROUTES,LearningScanRequest,learning_scan;
 Portfolio(Version),"learning_portfolio_evidence_upload_status",false,portfolio;
 Contract(Contract),"organisation_contract_upload_status",false,contract;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    p_document_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    p_document_id: String,
    p_version_id: String,
    p_organisation_id: String,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
async fn select(db: &mut PgConnection, d: &str, v: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.scan_doc',$1,true),set_config('luminovia.scan_version',$2,true)").bind(id(d)?).bind(id(v)?).execute(db).await?;
    Ok(())
}
async fn portfolio(db: &mut PgConnection, v: Version) -> Result<Value> {
    select(db, &v.p_document_id, &v.p_version_id).await?;
    let Some(r)=sqlx::query("select id::text,scope,kind,owner_id::text,uploaded_by::text,room_id::text,job_id::text,original_name,mime_type,size_bytes::bigint,status,current_version_id::text,created_at::text,expected_sha256 from private.scan_portfolio").fetch_optional(db).await? else{return Ok(Value::Null)};
    let mut d = json!({"size_bytes":r.try_get::<i64,_>("size_bytes")?,"created_at":instant(r.try_get("created_at")?)?,"deleted_at":null});
    for key in [
        "id",
        "scope",
        "kind",
        "owner_id",
        "uploaded_by",
        "room_id",
        "job_id",
        "original_name",
        "mime_type",
        "status",
        "current_version_id",
    ] {
        d[key] = json!(r.try_get::<Option<&str>, _>(key)?);
    }
    Ok(json!({"document":d,"sha256":r.try_get::<&str,_>("expected_sha256")?}))
}
async fn contract(db: &mut PgConnection, c: Contract) -> Result<Value> {
    select(db, &c.p_document_id, &c.p_version_id).await?;
    sqlx::query("select set_config('luminovia.scan_company',$1,true)")
        .bind(id(&c.p_organisation_id)?)
        .execute(&mut *db)
        .await?;
    sqlx::query("select organisation_id from private.scan_company")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let Some(r) = sqlx::query(
        "select document::text,status,scanner_version,sha256 from private.scan_contract",
    )
    .fetch_optional(db)
    .await?
    else {
        return Ok(Value::Null);
    };
    let sha = if matches!(r.try_get::<&str, _>("status")?, "clean" | "rejected")
        && r.try_get::<Option<&str>, _>("scanner_version")?.is_some()
    {
        r.try_get::<Option<&str>, _>("sha256")?
    } else {
        None
    };
    Ok(
        json!({"document":serde_json::from_str::<Value>(r.try_get("document")?).map_err(|_|INVALID)?,"sha256":sha}),
    )
}
