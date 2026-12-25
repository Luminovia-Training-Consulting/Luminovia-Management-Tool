//! Internal organisation, platform LMS and contact-review operations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use luminovia_domain::identifiers::uuid_lower;
use serde::Deserialize;
use sqlx::PgConnection;

mod assignments;
pub(crate) mod contacts;
pub(crate) mod create;
mod dao;
pub(super) use dao::signatures;
pub(crate) mod lms;

type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const CONFLICT: ReadError = ReadError::Conflict;

super::api_routes::api_routes! {
    ORGANISATIONS_ROUTES,OrganisationsRequest,organisations;
    Assignments(assignments::Course),"company_course_assignments",false,assignments::read;
    PlatformLms(Empty),"platform_lms_settings",false,lms::settings;
    SetPlatformLms(lms::Set),"set_platform_lms_enabled",true,lms::set;
    RetainedLms(lms::Company),"retained_company_lms",true,lms::retained;
    CreateCompany(create::Company),"create_account_organisation",true,create::company;
    ContactChoices(contacts::Page),"deletion_contact_choices",false,contacts::choices;
}

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "OrganisationsEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}

fn uuid(value: &str) -> Result<String> {
    uuid_lower(value).map_err(|_| BAD)
}

async fn context(db: &mut PgConnection, name: &'static str, value: &str) -> Result<()> {
    super::context_dao::named(db, name, value).await?;
    Ok(())
}

async fn lock(db: &mut PgConnection, sql: crate::invoice_repository::row_dao::Rows) -> Result<()> {
    sql.optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
