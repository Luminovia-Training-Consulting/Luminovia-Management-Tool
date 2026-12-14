//! Internal organisation, platform LMS and contact-review operations.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments};
use crate::identifiers::parse_uuid_bytes;
use serde::Deserialize;
use sqlx::PgConnection;

mod assignments;
mod contacts;
mod create;
mod lms;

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
#[serde(deny_unknown_fields)]
struct Empty {}

fn uuid(value: &str) -> Result<String> {
    parse_uuid_bytes(value).map_err(|_| BAD)?;
    Ok(value.to_ascii_lowercase())
}

async fn context(db: &mut PgConnection, name: &'static str, value: &str) -> Result<()> {
    sqlx::query("select set_config($1,$2,true)")
        .bind(name)
        .bind(value)
        .execute(db)
        .await?;
    Ok(())
}

async fn lock(db: &mut PgConnection, sql: &'static str) -> Result<()> {
    sqlx::query(sql).fetch_optional(db).await?.ok_or(DENIED)?;
    Ok(())
}
