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
mod favourites;
mod service;
mod time_actions;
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
#[serde(deny_unknown_fields)]
struct History {
    p_history: Option<bool>,
}
async fn changes(db: &mut PgConnection, p: History) -> Result<Value> {
    jobs::changes::desk(db, p.p_history.unwrap_or(false)).await
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tickets {
    #[serde(default)]
    p_search: String,
    #[serde(default)]
    p_status: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "forty")]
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
#[serde(deny_unknown_fields)]
struct Period {
    p_from: String,
    p_until: String,
    #[serde(default)]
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
#[serde(deny_unknown_fields)]
struct Mail {
    p_protocol: String,
}
async fn mail(db: &mut PgConnection, p: Mail) -> Result<Value> {
    let edition: String = sqlx::query_scalar(
        "select edition::text from private.oversight_actor where mail and writable",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if edition != "internal" {
        sqlx::query("select singleton from private.staff_mail_installation for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select id from private.staff_mail_profile for share")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
        sqlx::query("select role from private.staff_mail_roles order by role for share")
            .execute(&mut *db)
            .await?;
        if p.p_protocol != "smtp" {
            return Err(DENIED);
        }
    }
    let row=sqlx::query("select version::int,smtp_enabled,smtp_configured,imap_enabled,imap_configured from private.oversight_transport").fetch_optional(&mut *db).await?.ok_or(BAD)?;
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
    let ticket:String=sqlx::query_scalar("insert into private.staff_mail_tests(protocol,settings_version,requested_by) values($1,$2,auth.uid()) returning id::text").bind(&p.p_protocol).bind(version).fetch_one(&mut *db).await?;
    sqlx::query(if p.p_protocol == "smtp" {
        crate::activity_facts_sql::SMTP
    } else {
        crate::activity_facts_sql::IMAP
    })
    .bind(version)
    .bind(json!({"status":"requested"}).to_string())
    .execute(db)
    .await?;
    Ok(json!(ticket))
}

// Commands that depend on the result of an advisory lock must read fresh facts.
fn fresh<T>(_: &T) -> bool {
    true
}
