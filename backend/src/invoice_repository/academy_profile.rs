//! Signed-in Academy account, support, white-label and exam-file operations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use sqlx::PgConnection;

mod branding;
mod customer;
mod exams;
mod personal;
mod support;

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
    ACADEMY_PROFILE_ROUTES,AcademyProfileRequest,academy_profile;
    Personal(Empty),"academy_personal_settings",false,personal::read;
    SaveAppearance(personal::Appearance),"academy_save_appearance",true,personal::appearance;
    SaveName(personal::Name),"academy_save_display_name",true,personal::name;
    StudentExams(exams::Course),"academy_student_exam_pdf_options",false,exams::options;
    SupportAccess(support::Command),"academy_support_access",true,support::execute;
    CustomerSetup(customer::Settings),"academy_customer_setup",true,customer::save;
    WhiteLabel(branding::WhiteLabel),"save_academy_white_label",true,branding::save;
    ClearLogo(branding::Clear),"clear_academy_public_logo",true,branding::clear_logo;
    ClearIcon(branding::Clear),"clear_academy_pwa_icon",true,branding::clear_icon;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

fn uuid(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(key)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

async fn lock(db: &mut PgConnection, query: &'static str) -> Result<()> {
    sqlx::query(query).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
