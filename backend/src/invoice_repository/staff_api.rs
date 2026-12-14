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
mod service;
type Result<T> = std::result::Result<T, ReadError>;
const INVALID: ReadError = ReadError::Invalid;
const BAD: ReadError = ReadError::BadRequest;
const DENIED: ReadError = ReadError::Denied;
super::api_routes::api_routes! {
 STAFF_API_ROUTES,StaffApiRequest,staff_api;
 Changes(History),"assignment_changes_for_view",false,changes;
 Tickets(Tickets),"support_tickets",false,tickets;
 Timesheets(Period),"timesheets",false,timesheets;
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
async fn timesheets(db: &mut PgConnection, p: Period) -> Result<Value> {
    let (zone, review): (String, bool) =
        sqlx::query_as("select time_zone,review from private.staff_time_actor")
            .fetch_optional(&mut *db)
            .await?
            .ok_or(DENIED)?;
    if p.p_all && !review {
        return Err(DENIED);
    }
    let from = day(&p.p_from)?;
    let until = day(&p.p_until)?;
    if until <= from || until.duration_since(from).as_secs() > 93 * 86400 {
        return Err(BAD);
    }
    let tz = TimeZone::get(&zone).map_err(|_| INVALID)?;
    let start = utc(midnight(from, &tz)?);
    let end = utc(midnight(until, &tz)?);
    let rows=sqlx::query("select item::text,claim_id::text,job_id::text,title,lecturer_name,time_zone,starts_at::text,ends_at::text,break_minutes::int from private.staff_time_items t where (own or $1) and t.starts_at<$2::text::timestamptz and t.ends_at>$3::text::timestamptz order by t.starts_at desc,t.id limit 501")
 .bind(p.p_all).bind(&end).bind(&start).fetch_all(&mut *db).await?;
    if rows.len() > 500 {
        return Err(ReadError::TooLarge);
    }
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let mut item: Value = serde_json::from_str(row.try_get("item")?).map_err(|_| INVALID)?;
        for field in ["claim_id", "job_id", "title", "lecturer_name", "time_zone"] {
            item[field] = json!(row.try_get::<&str, _>(field)?);
        }
        let begins = stamp(row.try_get("starts_at")?)?.as_microsecond();
        let ends = stamp(row.try_get("ends_at")?)?.as_microsecond();
        item["minutes"] = json!(
            (ends - begins).div_euclid(60_000_000)
                - i64::from(row.try_get::<i32, _>("break_minutes")?)
        );
        items.push(item);
    }
    let slots=sqlx::query_scalar::<_,String>("select to_jsonb(s)::text from private.staff_time_sessions s where s.starts_at<$1::text::timestamptz and s.ends_at>$2::text::timestamptz and s.starts_at<now() order by s.starts_at,s.id limit 501").bind(end).bind(start).fetch_all(db).await?;
    if slots.len() > 500 {
        return Err(ReadError::TooLarge);
    }
    let sessions = slots
        .iter()
        .map(|s| serde_json::from_str::<Value>(s).map_err(|_| INVALID))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"time_zone":zone,"can_review":review,"items":items,"sessions":sessions}))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mail {
    p_protocol: String,
}
async fn mail(db: &mut PgConnection, p: Mail) -> Result<Value> {
    let internal: bool = sqlx::query_scalar(
        "select edition='internal' from private.oversight_actor where mail and writable",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    if !internal {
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
    sqlx::query("insert into private.staff_mail_log(actor_id,settings_version,action,details) values(auth.uid(),$1,$2,$3::text::jsonb)").bind(version).bind(format!("{}_tested",p.p_protocol)).bind(json!({"status":"requested"}).to_string()).execute(db).await?;
    Ok(json!(ticket))
}
