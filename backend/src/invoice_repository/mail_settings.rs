//! Mail administration. Write-only credentials and retries share the current
//! actor's mail administration permission, but have disjoint command scopes.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, oversight, parse_uuid_bytes,
    period::utc, preferences::inbox,
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod retry;
mod transport;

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
    let internal = sqlx::query_scalar::<_, String>(
        "select edition::text from private.oversight_actor where mail and writable",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?
        == "internal";
    if !internal {
        sqlx::query("select singleton from private.mail_admin_installation for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    }
    sqlx::query("select id from private.mail_admin_profile for share")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    sqlx::query("select role from private.mail_admin_roles order by role for share")
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.oversight_actor where mail and writable")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(internal)
}
