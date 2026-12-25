//! Signed-in Academy account, support, white-label and exam-file operations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use luminovia_domain::identifiers::uuid_lower;
use serde::Deserialize;
use sqlx::PgConnection;

pub(crate) mod branding;
pub(crate) mod customer;
pub use customer::academy_customer_settings_hooks;
mod dao;
pub(crate) mod exams;
use dao::{Gate, lock};
pub(crate) mod personal;
pub(crate) mod support;
pub use support::support_grant_signatures;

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
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AcademyProfileEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}

fn uuid(value: &str) -> Result<String> {
    uuid_lower(value).map_err(|_| BAD)
}

async fn context(db: &mut PgConnection, key: &'static str, value: &str) -> Result<()> {
    super::context_dao::named(db, key, value).await?;
    Ok(())
}
