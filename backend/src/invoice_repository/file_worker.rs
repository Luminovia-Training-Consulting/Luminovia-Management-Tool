//! Trusted-service file lifecycle. Call through the private worker transport,
//! commit only on success, and keep each remote write under its upload lease.
use crate::file_verification::FILE_VALIDATION_RECEIPT;
use crate::identifiers::parse_uuid_bytes;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};

mod lifecycle;
mod paths;

pub const FILE_WORKER_ROUTES: &[&str] = &[
    "/rest/v1/rpc/deletion_upload_begin",
    "/rest/v1/rpc/deletion_upload_end",
    "/rest/v1/rpc/start_document_upload_scan",
    "/rest/v1/rpc/complete_document_upload",
    "/rest/v1/rpc/record_document_upload_scan_failure",
    "/rest/v1/rpc/record_admin_file_download",
    "/rest/v1/rpc/learning_file_storage_path",
    "/rest/v1/rpc/course_submission_storage_path",
    "/rest/v1/rpc/wiki_attachment_storage_path",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerError {
    Denied,
    BadRequest,
    Superseded,
    StateChanged,
    Unavailable,
}
impl WorkerError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Denied => "42501",
            Self::BadRequest => "22023",
            Self::Superseded => "PT409",
            Self::StateChanged => "55000",
            Self::Unavailable => "58000",
        }
    }
}
impl From<sqlx::Error> for WorkerError {
    fn from(error: sqlx::Error) -> Self {
        match error.as_database_error().and_then(|e| e.code()).as_deref() {
            Some("42501") => Self::Denied,
            Some("22023" | "22P02" | "23514") => Self::BadRequest,
            Some("PT409") => Self::Superseded,
            Some("55000") => Self::StateChanged,
            _ => Self::Unavailable,
        }
    }
}
type Result<T> = std::result::Result<T, WorkerError>;
use WorkerError::{
    BadRequest as BAD, Denied as DENIED, StateChanged as STATE, Superseded as STALE,
};

const ACADEMY_FORMAT: &str = "Academy file validation v1 (no malware scan)";
const DELETION_LOCK: &str = "permanent-deletion";

pub async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    path: &str,
    body: &[u8],
) -> Result<Value> {
    let route = path.strip_prefix("/rest/v1/rpc/").unwrap_or(path);
    let db = &mut **tx;
    sqlx::query("select 1 where current_user='service_role' and current_setting('role',true)='service_role'")
        .fetch_optional(&mut *db).await?.ok_or(DENIED)?;
    if !FILE_WORKER_ROUTES
        .iter()
        .any(|path| path.strip_prefix("/rest/v1/rpc/") == Some(route))
    {
        return Err(DENIED);
    }
    sqlx::query("select set_config('luminovia.file_worker_installation',$1,true),set_config('luminovia.file_worker_route',$2,true)")
        .bind(id(installation)?).bind(route).execute(&mut *db).await?;
    let (edition, active): (String, bool) =
        sqlx::query_as("select edition,licensed_active from private.file_worker_installation")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    match route {
        "deletion_upload_begin" => lifecycle::begin(db, input(body)?).await,
        "deletion_upload_end" => lifecycle::end(db, input(body)?).await,
        "start_document_upload_scan" => {
            lifecycle::scan(db, input(body)?, lifecycle::Scan::Start, &edition, active).await
        }
        "complete_document_upload" => {
            let p: Completion = input(body)?;
            lifecycle::scan(
                db,
                p.target,
                lifecycle::Scan::Clean(&p.p_sha256, &p.p_scanner_version),
                &edition,
                active,
            )
            .await
        }
        "record_document_upload_scan_failure" => {
            let p: Failure = input(body)?;
            let scan = match (
                p.p_outcome.as_str(),
                p.p_sha256.as_deref(),
                p.p_scanner_version.as_deref(),
            ) {
                ("scan_error", None, None) => lifecycle::Scan::Error,
                ("rejected", Some(sha), Some(scanner)) => lifecycle::Scan::Rejected(sha, scanner),
                _ => return Err(BAD),
            };
            lifecycle::scan(db, p.target, scan, &edition, active).await
        }
        "record_admin_file_download" => paths::audit(db, input(body)?).await,
        "learning_file_storage_path" => paths::learning(db, input(body)?).await,
        "course_submission_storage_path" => paths::submission(db, input(body)?).await,
        "wiki_attachment_storage_path" => paths::wiki(db, input(body)?).await,
        _ => Err(DENIED),
    }
}
fn input<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body).map_err(|_| BAD)
}

#[derive(Deserialize)]
struct Completion {
    #[serde(flatten)]
    target: lifecycle::LeaseTarget,
    p_sha256: String,
    p_scanner_version: String,
}

#[derive(Deserialize)]
struct Failure {
    #[serde(flatten)]
    target: lifecycle::LeaseTarget,
    p_outcome: String,
    p_sha256: Option<String>,
    p_scanner_version: Option<String>,
}

fn id(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

fn digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|v| matches!(v,b'0'..=b'9'|b'a'..=b'f'))
}

fn format_receipt(version: &str, edition: &str) -> bool {
    version == FILE_VALIDATION_RECEIPT
        || (version == ACADEMY_FORMAT
            && matches!(edition, "customer-managed" | "customer-self-hosted"))
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

async fn present(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

// The dedicated login owns the two existing read-only registry predicates.
// The scoped service view has already established the connection's installation
// and chosen this document. The general service role gets no new privileges.
async fn file_predicate(db: &mut PgConnection, query: &'static str, id: &str) -> Result<bool> {
    sqlx::query("set local role none").execute(&mut *db).await?;
    let result = sqlx::query_scalar(query)
        .bind(id)
        .fetch_one(&mut *db)
        .await?;
    sqlx::query("set local role service_role")
        .execute(db)
        .await?;
    Ok(result)
}

async fn fenced(db: &mut PgConnection, id: &str) -> Result<bool> {
    file_predicate(
        db,
        "select private.deletion_document_fenced($1::text::uuid)",
        id,
    )
    .await
}
