//! Signed-in operations only. The account-token dispatcher has a separate
//! service entry point and is deliberately absent from the browser routes.
use super::{
    InvoiceRepository, InvoiceSession, ReadError, arguments, assistance, jobs,
    period::{midnight, stamp, utc},
};
use jiff::{civil::Date, tz::TimeZone};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
mod clock_dao;
pub(crate) mod favourites;
mod service;
pub(crate) mod time_actions;
pub use clock_dao::clock_hooks;
mod time_dao;
mod timesheets;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 STAFF_API_ROUTES,StaffApiRequest,staff_api;
 Changes(History),"assignment_changes_for_view",false,changes;
 Tickets(Tickets),"support_tickets",false,tickets;
 Timesheets(Period),"timesheets",false,timesheets::read;
 TimeHistory(time_actions::History),"timesheet_history",false,time_actions::history;
 TimeSave(time_actions::Save),"save_timesheet",true,time_actions::save,fresh;
 TimeManage(time_actions::Manage),"manage_timesheet",true,time_actions::manage,fresh;
 Favourites(favourites::Search),"my_favourites",false,favourites::read;
 SetFavourite(favourites::Change),"set_favourite",true,favourites::write,fresh;
 Mail(Mail),"queue_mail_connection_test",true,mail;
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AssignmentChangesForViewInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct History {
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_history: Option<bool>,
}
async fn changes(db: &mut PgConnection, p: History) -> Result<Value> {
    jobs::changes::desk(db, p.p_history.unwrap_or(false)).await
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SupportTicketsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Tickets {
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_status: String,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional = nullable))]
    p_before_id: Option<String>,
    #[serde(default = "forty")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i64>", optional))]
    p_limit: i64,
}
fn forty() -> i64 {
    40
}
async fn tickets(db: &mut PgConnection, p: Tickets) -> Result<Value> {
    let visible = json!({"p_scope":"visible","p_search":p.p_search,"p_status":p.p_status,"p_before_at":p.p_before_at,"p_before_id":p.p_before_id,"p_limit":p.p_limit});
    assistance::tickets::inbox(db, serde_json::from_value(visible).map_err(|_| BAD)?).await
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "TimesheetsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Period {
    p_from: String,
    p_until: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<bool>", optional))]
    p_all: bool,
}
fn day(s: &str) -> Result<Date> {
    let date = s.parse::<Date>().map_err(|_| BAD)?;
    if date.to_string() != s {
        return Err(BAD);
    }
    Ok(date)
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "QueueMailConnectionTestInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Mail {
    p_protocol: String,
}
async fn mail(db: &mut PgConnection, p: Mail) -> Result<Value> {
    let edition = super::mail_settings::edition(db).await?;
    if edition != "internal" {
        crate::invoice_repository::row_dao::staff_mail_installation()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::staff_mail_profile()
            .optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        crate::invoice_repository::row_dao::staff_mail_roles()
            .drain(&mut *db)
            .await?;
        if p.p_protocol != "smtp" {
            return Err(DENIED);
        }
    }
    let row = crate::invoice_repository::projection_dao::oversight_transport_by_version()
        .row_optional(&mut *db)
        .await?
        .ok_or(BAD)?;
    let ready = match p.p_protocol.as_str() {
        "smtp" => {
            row.try_get::<bool, _>("smtp_enabled")? && row.try_get::<bool, _>("smtp_configured")?
        }
        "imap" => {
            row.try_get::<bool, _>("imap_enabled")? && row.try_get::<bool, _>("imap_configured")?
        }
        _ => false,
    };
    if !ready {
        return Err(BAD);
    }
    let version = row.try_get::<i32, _>("version")?;
    let ticket = super::mail_settings::request_test(db, &p.p_protocol, version).await?;
    Ok(json!(ticket))
}

// Commands that depend on the result of an advisory lock must read fresh facts.
fn fresh<T>(_: &T) -> bool {
    true
}
