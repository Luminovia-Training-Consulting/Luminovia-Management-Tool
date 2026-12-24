//! Authenticated status reads only. Scanner writes are worker-only.
mod dao;
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes, records::instant,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod policy {
    //! Classify the immutable upload and its actor before acquiring or writing a
    //! lease. Every write still rechecks the current database authorization, file
    //! links, scanner digest, exam window and deletion fences.
    use super::{DENIED, Result, Row};
    use sqlx::postgres::PgRow;

    #[derive(Clone, Copy, Eq, PartialEq)]
    pub(super) enum Scope {
        Academy,
        Submission,
        Learning,
    }
    impl Scope {
        pub(super) fn name(self) -> &'static str {
            match self {
                Self::Academy => "academy",
                Self::Submission => "submission",
                Self::Learning => "learning",
            }
        }

        pub(super) fn admit(self, row: &PgRow) -> Result<()> {
            let staff = row.try_get::<bool, _>("manager")? || row.try_get::<bool, _>("teacher")?;
            let client = row.try_get::<bool, _>("client")?;
            let verified = row.try_get::<bool, _>("verified")?;
            let learner = verified && row.try_get::<bool, _>("learner")?;
            let premium = row.try_get::<bool, _>("premium")?;
            let kind = row.try_get::<&str, _>("kind")?;
            let purpose = row.try_get::<Option<&str>, _>("purpose")?;
            let allowed = match (self, kind, purpose) {
                (Self::Learning, "portfolio_evidence", None) => verified,
                (Self::Learning, "scorm_package" | "h5p_package", None) => staff,
                (Self::Academy, "chat", Some("course_chat")) => premium && (staff || learner),
                (Self::Academy, "material", Some("material")) => staff || client,
                (Self::Academy, "material", Some("attendance_evidence" | "student_exam")) => {
                    premium && (staff || client && !row.try_get::<bool, _>("mixed")?)
                }
                (Self::Academy, "material", Some("exam_staff")) => premium && staff,
                (Self::Submission, "participant_submission", None) => premium && learner,
                _ => false,
            };
            if !allowed {
                return Err(DENIED);
            }
            Ok(())
        }
    }
}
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
    local_context!(db,
        "scan_doc" => id(d)?,
        "scan_version" => id(v)?,
    )
    .await?;
    Ok(())
}
async fn portfolio(db: &mut PgConnection, v: Version) -> Result<Value> {
    select(db, &v.p_document_id, &v.p_version_id).await?;
    let Some(r) = crate::invoice_repository::projection_dao::scan_portfolio()
        .row_optional(db)
        .await?
    else {
        return Ok(Value::Null);
    };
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
    local_context!(&mut *db, "scan_company" => id(&c.p_organisation_id)?).await?;
    crate::invoice_repository::row_dao::scan_company()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    let Some(r) = crate::invoice_repository::projection_dao::scan_contract()
        .row_optional(db)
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
