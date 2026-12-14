//! Profile disclosure, personal preferences and the welcome flow.
use super::{
    InvoiceRepository, InvoiceSession, MAX_PAYMENTS, ReadError, arguments, parse_uuid_bytes,
    period::{bounded, stamp},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod account;
mod courses;
mod details;
mod directory;
mod welcome;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const INVALID: ReadError = ReadError::Invalid;
const DENIED: ReadError = ReadError::Denied;
const LIMIT: i64 = MAX_PAYMENTS as i64 + 1;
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
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Person {
    p_user_id: String,
}
async fn select_person(db: &mut PgConnection, q: Person) -> Result<()> {
    parse_uuid_bytes(&q.p_user_id).map_err(|_| BAD)?;
    sqlx::query("select set_config('luminovia.profile_user',$1,true)")
        .bind(q.p_user_id)
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.profiles_target")
        .fetch_optional(db)
        .await?
        .ok_or(DENIED)?;
    Ok(())
}
