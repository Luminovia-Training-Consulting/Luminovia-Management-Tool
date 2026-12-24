//! Mail administration. Write-only credentials and retries share the current
//! actor's mail administration permission, but have disjoint command scopes.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, oversight, parse_uuid_bytes,
    period::utc, preferences::inbox,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod dao;
pub(crate) mod retry;
pub(crate) mod transport;
mod transport_dao;
pub use transport_dao::mail_state_statements;
pub(super) use transport_dao::request_test;
pub(super) async fn edition(db: &mut PgConnection) -> Result<String> {
    dao::edition(db).await?.ok_or(DENIED)
}

// Both the failure list and the locked write use the same course-mail policy.
// The write additionally checks live preferences, visibility and the release.
pub(super) fn course_retry_allowed(
    state: &str,
    same_occurrence: bool,
    retries: usize,
    internal: bool,
    kind: &str,
) -> bool {
    state == "failed"
        && same_occurrence
        && retries < 3
        && (internal
            || matches!(
                kind,
                "academy_course_enrolled" | "course_resource_shared" | "course_attendance_updated"
            ))
}

type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
 MAIL_SETTINGS_ROUTES,MailSettingsRequest,mail_settings;
 Retry(retry::Input),"retry_course_mail_delivery",true,retry::retry;
 Save(transport::Input),"save_mail_configuration",true,transport::save;
}

async fn admin(db: &mut PgConnection) -> Result<bool> {
    let internal = edition(db).await? == "internal";
    if !internal {
        crate::invoice_repository::row_dao::mail_admin_installation()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    crate::invoice_repository::row_dao::mail_admin_profile()
        .optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    crate::invoice_repository::row_dao::mail_admin_roles()
        .drain(&mut *db)
        .await?;
    edition(db).await?;
    Ok(internal)
}
