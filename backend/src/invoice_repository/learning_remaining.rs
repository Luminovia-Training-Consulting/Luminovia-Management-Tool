//! Side effects computed by the same transaction that changes the LMS row.
use super::ReadError;
use serde_json::json;
use sqlx::PgConnection;
type Result<T> = std::result::Result<T, ReadError>;

pub(super) fn attendance_register_status<'a>(
    previous_state: &str,
    previous_register: Option<&str>,
    state: &str,
    register: Option<&'a str>,
) -> Option<&'a str> {
    if previous_state != state && previous_register == register {
        match state {
            "attended" => Some("present"),
            "absent" => Some("absent"),
            _ => None,
        }
    } else {
        register
    }
}

pub(super) async fn completion_pdf_brand(db: &mut PgConnection) -> Result<Option<String>> {
    let source = crate::invoice_repository::projection_dao::learning_completion_brand_facts()
        .record_optional::<(
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        )>(db)
        .await?;
    Ok(source.map(|(name, short_name, theme_color, release_name, release_short_name, release_theme_color)|{
        json!({
            "name":name.or(release_name).unwrap_or_else(||"Academy".to_owned()),
            "short_name":short_name.or(release_short_name).unwrap_or_else(||"Academy".to_owned()),
            "theme_color":theme_color.or(release_theme_color).unwrap_or_else(||"#172b4b".to_owned()),
        }).to_string()
    }))
}

pub(super) async fn readiness_task_notice(db: &mut PgConnection, key: &str) -> Result<()> {
    local_context!(&mut *db, "readiness_notice_task" => key).await?;
    super::publication::readiness(db, jiff::Timestamp::now().to_string()).await?;
    Ok(())
}
