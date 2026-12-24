//! Profile disclosure, personal preferences and the welcome flow.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, stamp},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
pub(crate) mod account;
mod dao;
pub use dao::account_hooks;
mod courses;
pub(crate) mod details;
pub(crate) mod directory;
pub(crate) mod managed;
pub(crate) mod welcome;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 PROFILES_ROUTES,ProfilesRequest,profiles;
 Directory(directory::Query),"session_directory",false,directory::read;
 Own(Empty),"own_profile_details",false,details::own;
 Person(Person),"person_profile",false,details::person;
 Courses(Person),"profile_courses",false,courses::list;
 Save(details::Save),"save_profile_details",true,details::save;
 Welcome(Empty),"get_welcome_progress",false,welcome::get;
 Progress(welcome::Save),"save_welcome_progress",true,welcome::save;
 Account(Empty),"account_me",false,account::get;
 Update(account::Save),"save_account_profile",true,account::save;
 ManagedRead(Person),"managed_profile_details",false,managed::read;
 ManagedSave(managed::Save),"save_managed_profile_details",true,managed::save;
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PersonProfileInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Person {
    p_user_id: String,
}
async fn select_person(db: &mut PgConnection, q: Person) -> Result<()> {
    parse_uuid_bytes(&q.p_user_id).map_err(|_| BAD)?;
    local_context!(&mut *db, "profile_user" => q.p_user_id).await?;
    crate::invoice_repository::row_dao::profiles_target()
        .optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
