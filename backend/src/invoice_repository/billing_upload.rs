//! User-scoped upload reservations and status only. The files service
//! verifies the bytes before it can enter the separate worker transaction.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
    reservations,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
pub mod worker;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const STALE: ReadError = ReadError::Conflict;
super::api_routes::api_routes! {
 BILLING_UPLOAD_ROUTES,BillingUploadRequest,billing_upload;
 Permission(Version),"can_finalize_invoice_upload",false,permission;
 Receipt(Version),"expense_receipt_upload_status",false,status;
 Reserve(Reserve),"reserve_expense_receipt",true,reserve;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    p_document_id: String,
    p_version_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reserve {
    p_name: String,
    p_mime: String,
    p_size: i64,
    p_client_id: String,
    p_sha256: String,
}
fn id(s: &str) -> Result<String> {
    parse_uuid_bytes(s).map_err(|_| BAD)?;
    Ok(s.to_ascii_lowercase())
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
/// Reservation and byte release must agree, including for previously stored rows.
pub(super) fn valid_receipt(mime: &str, size: i64, sha: &str) -> bool {
    (1..=10_485_760).contains(&size)
        && digest(sha)
        && matches!(
            mime,
            "application/pdf" | "image/png" | "image/jpeg" | "image/webp"
        )
}
async fn select(db: &mut PgConnection, document: &str, version: &str) -> Result<()> {
    sqlx::query("select set_config('luminovia.billing_document',$1,true),set_config('luminovia.billing_version',$2,true)")
 .bind(id(document)?).bind(id(version)?).execute(db).await?;
    Ok(())
}
async fn permission(db: &mut PgConnection, v: Version) -> Result<Value> {
    select(db, &v.p_document_id, &v.p_version_id).await?;
    let allowed = sqlx::query("select id from private.billing_upload_invoice")
        .fetch_optional(db)
        .await?
        .is_some();
    Ok(Value::Bool(allowed))
}
async fn status(db: &mut PgConnection, v: Version) -> Result<Value> {
    select(db, &v.p_document_id, &v.p_version_id).await?;
    let Some(r)=sqlx::query("select id::text,scope,kind,owner_id::text,uploaded_by::text,room_id::text,job_id::text,
 original_name,mime_type,size_bytes::bigint,status::text,version_id::text,created_at::text,expected_sha256 from private.billing_upload_status")
 .fetch_optional(db).await? else{return Ok(Value::Null)};
    let mut doc = json!({"current_version_id":r.try_get::<String,_>("version_id")?,"deleted_at":null,
 "size_bytes":r.try_get::<i64,_>("size_bytes")?,"created_at":instant(r.try_get("created_at")?)?});
    for field in [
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
    ] {
        doc[field] = json!(r.try_get::<Option<String>, _>(field)?);
    }
    Ok(json!({"document":doc,"sha256":r.try_get::<String,_>("expected_sha256")?}))
}
async fn reserve(db: &mut PgConnection, q: Reserve) -> Result<Value> {
    sqlx::query("select id from private.case_actor where lecturer")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !valid_receipt(&q.p_mime, q.p_size, &q.p_sha256) {
        return Err(BAD);
    }
    let result = reservations::reserve_expense_document(
        db,
        &q.p_name,
        &q.p_mime,
        q.p_size,
        &id(&q.p_client_id)?,
    )
    .await?;
    let version = result["version_id"].as_str().ok_or(INVALID)?;
    select(db, result["document_id"].as_str().ok_or(INVALID)?, version).await?;
    // A successful insert returns the persisted digest. Only idempotent
    // retries need another snapshot to read a concurrently inserted receipt.
    let inserted: Option<String> = sqlx::query_scalar(
        "insert into private.billing_upload_write_receipt(version_id,owner_id,expected_sha256)
         values($1::text::uuid,auth.uid(),$2) on conflict(version_id) do nothing
         returning expected_sha256",
    )
    .bind(version)
    .bind(&q.p_sha256)
    .fetch_optional(&mut *db)
    .await?;
    let digest = match inserted {
        Some(value) => value,
        None => sqlx::query_scalar(
            "select expected_sha256 from private.billing_upload_write_receipt
             where version_id=$1::text::uuid",
        )
        .bind(version)
        .fetch_optional(db)
        .await?
        .ok_or(STALE)?,
    };
    if digest != q.p_sha256 {
        return Err(STALE);
    }
    Ok(result)
}
