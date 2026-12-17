//! Trusted-service file lifecycle. Call through the private worker transport,
//! commit only on success, and keep each remote write under its upload lease.
use crate::file_verification::{
    FILE_VALIDATION_RECEIPT, SCANNER_PREFIX, accepted_file_receipt, format_receipt,
};
use crate::identifiers::parse_uuid_bytes;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction};

mod academy_asset_input;
mod academy_public_asset;
mod audit_dao;
mod document_download;
mod document_headers;
mod document_input;
mod evidence;
mod file_request;
mod licence;
mod lifecycle;
mod paths;
mod pdf;
mod scanner_receipt;
mod upload_input;
mod upload_mode;

pub use academy_asset_input::academy_asset_input;
pub use academy_public_asset::academy_public_asset;
pub(super) use academy_public_asset::academy_public_asset_value;
pub use document_download::DownloadPlan;
pub use document_input::{document_input, document_input_value};
pub use file_request::{file_download_request, file_request, multipart_limits};
pub use pdf::{PdfError, render_pdf, render_pdf_bytes, render_pdf_value};
pub use scanner_receipt::{scanner_receipt, scanner_version_valid};
pub use upload_input::{upload_input, upload_input_parts};

/// The Edge process passes only deployment settings, never request fields.
/// No host is returned: the transport must use its own configured address.
pub fn scanner_policy(body: &[u8]) -> Value {
    use crate::file_verification::{ScannerConfiguration, scanner_target};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Settings {
        mode: Option<String>,
        hostname: Option<String>,
        port: Option<String>,
    }
    let Ok(input) = serde_json::from_slice::<Settings>(body) else {
        return Value::Null;
    };
    match scanner_target(ScannerConfiguration {
        mode: input.mode.as_deref(),
        hostname: input.hostname.as_deref(),
        port: input.port.as_deref(),
    }) {
        Ok(None) => json!({"format":FILE_VALIDATION_RECEIPT}),
        Ok(Some((_, port))) => json!({"port":port}),
        Err(()) => Value::Null,
    }
}

/// Validate a client avatar with a bounded standard-base64 input. This pure
/// projection intentionally does not acquire a database connection.
pub fn validate_avatar(body: &[u8]) -> Value {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        base64: String,
        max_exclusive: usize,
    }
    const LIMIT: usize = 2 * 1024 * 1024 + 1;
    let Ok(input) = serde_json::from_slice::<Input>(body) else {
        return Value::Null;
    };
    if !(58..=LIMIT).contains(&input.max_exclusive)
        || input.base64.len() > (input.max_exclusive - 1).div_ceil(3) * 4
    {
        return Value::Null;
    }
    // STANDARD requires canonical padding and rejects nonzero trailing bits.
    let Ok(bytes) = STANDARD.decode(input.base64) else {
        return Value::Null;
    };
    validate_avatar_bytes(&bytes, input.max_exclusive)
        .map(|(width, height)| json!({"width": width, "height": height}))
        .unwrap_or(Value::Null)
}

/// Direct native callers already hold the bytes. Only the IPC boundary
/// serializes dimensions into JSON.
pub fn validate_avatar_bytes(bytes: &[u8], max_exclusive: usize) -> Option<(u32, u32)> {
    if !(58..=2 * 1024 * 1024 + 1).contains(&max_exclusive) {
        return None;
    }
    super::png::validate(bytes, max_exclusive)
}

pub const FILE_WORKER_ROUTES: &[&str] = &[
    "/rest/v1/rpc/deletion_upload_begin",
    "/rest/v1/rpc/deletion_upload_end",
    "/rest/v1/rpc/start_document_upload_scan",
    "/rest/v1/rpc/complete_document_upload",
    "/rest/v1/rpc/record_document_upload_scan_failure",
    "/rest/v1/rpc/file_evidence_metadata",
    "/rest/v1/rpc/record_evidence_download",
    "/rest/v1/rpc/record_document_download",
    "/rest/v1/rpc/record_job_source_download",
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

const DELETION_LOCK: &str = "permanent-deletion";

/// Native requests borrow server-constructed fields. The private socket must
/// deserialize straight into the target type so duplicate keys are rejected.
pub enum FileInput<'a> {
    Wire(&'a [u8]),
    Native(&'a Value),
}
impl FileInput<'_> {
    pub(super) fn object<T: DeserializeOwned>(self) -> Option<T> {
        match self {
            Self::Wire(bytes) => super::arguments(bytes),
            Self::Native(value) if value.is_object() => T::deserialize(value).ok(),
            _ => None,
        }
    }

    fn parse<T: DeserializeOwned>(self) -> Result<T> {
        match self {
            Self::Wire(bytes) => input(bytes),
            Self::Native(value) => T::deserialize(value).map_err(|_| BAD),
        }
    }
}

pub async fn execute(
    tx: &mut Transaction<'_, Postgres>,
    installation: &str,
    path: &str,
    body: FileInput<'_>,
) -> Result<Value> {
    let route = path.strip_prefix("/rest/v1/rpc/").unwrap_or(path);
    let db = &mut **tx;
    if !FILE_WORKER_ROUTES
        .iter()
        .any(|path| path.strip_prefix("/rest/v1/rpc/") == Some(route))
    {
        return Err(DENIED);
    }
    // Pin the request only for a verified service role, in one round trip.
    worker_context!(&mut *db,
        "file_worker_installation" => id(installation)?,
        "file_worker_route" => route,
    )
    .await?
    .ok_or(DENIED)?;
    let licence::Licence {
        edition,
        active,
        readable,
    } = licence::load(db).await?;
    match route {
        "deletion_upload_begin" => lifecycle::begin(db, body.parse()?).await,
        "deletion_upload_end" => lifecycle::end(db, body.parse()?).await,
        "start_document_upload_scan" => {
            lifecycle::scan(db, body.parse()?, lifecycle::Scan::Start, &edition, active).await
        }
        "complete_document_upload" => {
            let p: Completion = body.parse()?;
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
            let p: Failure = body.parse()?;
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
        "file_evidence_metadata" | "record_evidence_download" => {
            evidence::execute(
                db,
                body.parse()?,
                route == "record_evidence_download",
                readable,
            )
            .await
        }
        "record_document_download" => paths::document_download(db, body.parse()?).await,
        "record_job_source_download" => paths::source_download(db, body.parse()?).await,
        "record_admin_file_download" => paths::audit(db, body.parse()?).await,
        "learning_file_storage_path" => paths::learning(db, body.parse()?, readable).await,
        "course_submission_storage_path" => paths::submission(db, body.parse()?, readable).await,
        "wiki_attachment_storage_path" => paths::wiki(db, body.parse()?).await,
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

pub(super) use crate::upload_policy::canonical_sha256 as digest;

/// Receipt length is a property of the upload channel. Neither academy
/// nor course submissions use the compact rejection format.
pub(super) enum Verdict {
    Clean,
    Rejected,
    ExtendedRejection,
}

impl Verdict {
    pub(super) fn audit(self, scanner: &str, edition: &str) -> Option<&'static str> {
        let limit = if matches!(self, Self::Rejected) {
            200
        } else {
            1024
        };
        if scanner.contains('\0') || scanner.chars().nth(limit).is_some() {
            return None;
        }
        match self {
            Self::Clean if format_receipt(scanner, edition) => Some("document.format_validated"),
            Self::Clean if scanner.starts_with(SCANNER_PREFIX) => Some("document.scan_clean"),
            Self::Rejected if scanner == SCANNER_PREFIX => None,
            Self::Rejected | Self::ExtendedRejection if scanner.starts_with(SCANNER_PREFIX) => {
                Some("document.scan_rejected")
            }
            _ => None,
        }
    }
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    super::context_dao::named(db, key, value).await?;
    Ok(())
}

async fn present(
    db: &mut PgConnection,
    query: crate::invoice_repository::row_dao::Rows,
) -> Result<()> {
    query.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}

// Deletion confirmation records storage fences for all selected versions.
// Pending owner, uploader, job and room removals also fence the exact upload.
async fn fenced(db: &mut PgConnection, id: &str) -> Result<bool> {
    let facts: Option<(bool, bool)> =
        crate::invoice_repository::projection_dao::file_worker_fence_facts_for_document_id(id)
            .record_optional(db)
            .await?;
    Ok(facts.is_none_or(|(operation, storage)| operation || storage))
}
