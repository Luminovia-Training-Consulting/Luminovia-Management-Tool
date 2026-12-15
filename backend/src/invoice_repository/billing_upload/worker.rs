//! Trusted files worker boundary. No HTTP deserializer or user routes.
//! The caller verifies the exact immutable bytes, holds the upload lease,
//! and passes the installation configured for this worker plus the actor
//! from the verified session. Commit only on success, roll back on error.
use super::{BAD, DENIED, INVALID, ReadError, STALE, digest, id};
use sqlx::{Postgres, Transaction};

pub struct Completion<'a> {
    pub installation: &'a str,
    pub actor: &'a str,
    pub document_id: &'a str,
    pub version_id: &'a str,
    pub lease_id: &'a str,
    pub sha256: &'a str,
    pub scanner_version: &'a str,
}
pub async fn complete_invoice_upload(
    tx: &mut Transaction<'_, Postgres>,
    input: Completion<'_>,
) -> Result<(), ReadError> {
    complete(tx, input, true).await
}
/// Only for the expense-receipt branch of the files service. Other kinds
/// have separate validation, authorization and retention requirements.
pub async fn complete_expense_receipt(
    tx: &mut Transaction<'_, Postgres>,
    input: Completion<'_>,
) -> Result<(), ReadError> {
    complete(tx, input, false).await
}

async fn complete(
    tx: &mut Transaction<'_, Postgres>,
    input: Completion<'_>,
    invoice: bool,
) -> Result<(), ReadError> {
    let db = &mut **tx;
    let scanner = input.scanner_version;
    let max = if invoice { 200 } else { 1024 };
    if !digest(input.sha256)
        || !(1..=max).contains(&scanner.chars().count())
        || scanner.contains('\0')
        || (!invoice && !crate::file_verification::accepted_file_receipt(scanner, "internal"))
    {
        return Err(BAD);
    }
    let actor = id(input.actor)?;
    let document = id(input.document_id)?;
    let version = id(input.version_id)?;
    let lease = id(input.lease_id)?;
    let kind = if invoice {
        "invoice"
    } else {
        "expense_receipt"
    };
    // A single statement verifies the worker role and sets every local
    // scope value before the protected views are read. No scope is
    // installed if either role check fails.
    sqlx::query(
        "select set_config('luminovia.billing_installation',$1,true),
                set_config('luminovia.billing_actor',$2,true),
                set_config('luminovia.billing_lease',$3,true),
                set_config('luminovia.billing_kind',$4,true),
                set_config('luminovia.billing_sha256',$5,true),
                set_config('luminovia.billing_scanner',$6,true),
                set_config('luminovia.billing_document',$7,true),
                set_config('luminovia.billing_version',$8,true)
         where current_user='service_role' and current_setting('role',true)='service_role'",
    )
    .bind(id(input.installation)?)
    .bind(&actor)
    .bind(&lease)
    .bind(kind)
    .bind(input.sha256)
    .bind(scanner)
    .bind(&document)
    .bind(&version)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let owner: String =
        sqlx::query_scalar("select owner_id::text from private.billing_worker_scope")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    let profiles =
        sqlx::query("select p.id from private.billing_worker_profile p order by p.id for share")
            .fetch_all(&mut *db)
            .await?;
    if profiles.len() != if owner == actor { 1 } else { 2 } {
        return Err(DENIED);
    }
    sqlx::query("select id from private.billing_worker_lease where id=$1::text::uuid for share")
        .bind(&lease)
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query(
        "select document_id from private.billing_worker_authorized where owner_id=$1::text::uuid",
    )
    .bind(&owner)
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let doc:String=sqlx::query_scalar("select status::text from private.billing_worker_document where id=$1::text::uuid and owner_id=$2::text::uuid for update")
 .bind(&document).bind(&owner).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    let state:Option<String>=sqlx::query_scalar("select status::text from private.billing_worker_version where id=$1::text::uuid for update")
 .bind(&version).fetch_optional(&mut *db).await?;
    // A repeated receipt completion with a recorded digest never audits twice.
    if !invoice && doc == "clean" && state.as_deref() == Some("clean") {
        return Ok(());
    }
    if state.as_deref() != Some("scanning") || (!invoice && doc != "scanning") {
        return Err(if invoice { DENIED } else { STALE });
    }
    let updated = sqlx::query(crate::admin_activity::BILLING)
        .bind(input.sha256)
        .bind(scanner)
        .bind(&version)
        .bind(&document)
        .execute(&mut *db)
        .await?;
    if updated.rows_affected() != 1 {
        return Err(STALE);
    }
    let updated=sqlx::query("update private.billing_worker_document set status='clean' where id=$1::text::uuid and current_version_id=$2::text::uuid")
 .bind(&document).bind(&version).execute(&mut *db).await?;
    if updated.rows_affected() != 1 {
        return Err(STALE);
    }
    let action = if scanner == crate::file_verification::FILE_VALIDATION_RECEIPT {
        "document.format_validated"
    } else {
        "document.scan_clean"
    };
    let event = sqlx::query(crate::admin_activity::BILLING_SCAN)
        .bind(&actor)
        .bind(action)
        .bind(&document)
        .execute(&mut *db)
        .await?;
    if event.rows_affected() != 1 {
        return Err(INVALID);
    }
    Ok(())
}
pub const BILLING_WORKER_ROUTES: &[&str] = &["/rest/v1/rpc/complete_invoice_upload"];

/// Only for the verified Edge files worker. The ordinary document worker
/// handles complete_document_upload, including expense receipts.
pub async fn execute(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    installation: &str,
    path: &str,
    body: crate::invoice_repository::file_worker::FileInput<'_>,
) -> Result<serde_json::Value, ReadError> {
    if !BILLING_WORKER_ROUTES.contains(&path) {
        return Err(DENIED);
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Payload {
        p_document_id: String,
        p_version_id: String,
        p_lease_id: String,
        p_sha256: String,
        p_scanner_version: String,
    }
    let p: Payload = body.object().ok_or(BAD)?;
    let actor = super::super::learning_scan::worker::verified_uploader(
        tx,
        installation,
        &p.p_document_id,
        &p.p_version_id,
    )
    .await?;
    complete_invoice_upload(
        tx,
        Completion {
            installation,
            actor: &actor,
            document_id: &p.p_document_id,
            version_id: &p.p_version_id,
            lease_id: &p.p_lease_id,
            sha256: &p.p_sha256,
            scanner_version: &p.p_scanner_version,
        },
    )
    .await?;
    Ok(serde_json::Value::Null)
}
