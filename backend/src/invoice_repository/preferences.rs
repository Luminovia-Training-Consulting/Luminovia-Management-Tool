//! Self-service notification and calendar settings. Bind the actual actor
//! from the verified session, use column-specific optimistic revisions.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, period::utc};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
mod attention;
mod availability;
mod channels;
mod inbox;
mod invitations;
mod planner;
mod series;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const STALE: ReadError = ReadError::Conflict;
const INVALID: ReadError = ReadError::Invalid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Update<T> {
    p_payload: T,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Palette {
    p_expected_version: i32,
    p_personal_event_color: String,
    p_assignment_event_color: String,
    p_customer_event_color: String,
}
// Path, parameter type, transaction mode and handler are kept together.
macro_rules! routes{
    ($($name:ident($input:ty),$route:literal,$write:literal,$handler:path);+ $(;)?)=>{
        pub const PERSONAL_ROUTES:&[&str]=&[$(concat!("/rest/v1/rpc/",$route)),+];
        enum Action{$($name($input)),+}
        pub struct PersonalRequest(Action);
        impl PersonalRequest{
            pub fn parse(path:&str,body:&[u8])->Option<Self>{
                let body=if body.is_empty(){b"{}".as_slice()}else{body};
                Some(Self(match path.strip_prefix("/rest/v1/rpc/")?{
                    $($route=>Action::$name(arguments(body)?),)+
                    _=>return None,
                }))
            }
        }
        impl InvoiceRepository{
            pub async fn personal(&self,session:InvoiceSession,req:PersonalRequest)->Result<Vec<u8>>{
                let (path,write)=match &req.0{$(Action::$name(_)=>(concat!("/rpc/",$route),$write),)+};
                let mut tx=self.transaction(&session,false,path,write).await?;
                let data=match req.0{$(Action::$name(input)=>$handler(&mut tx,input).await?,)+};
                tx.commit().await?;
                serde_json::to_vec(&data).map_err(|_|INVALID)
            }
        }
    }
}
routes! {
    CalendarCourses(planner::schedule::Window),"calendar_course_runs",false,planner::schedule::courses;
    CalendarAssignments(planner::schedule::Metadata),"assignment_calendar_metadata",false,planner::schedule::metadata;
    CalendarSnapshot(planner::batch::Snapshot),"json_calendar_snapshot",false,planner::batch::snapshot;
    CalendarCommands(planner::batch::Request),"apply_json_calendar_commands",true,planner::batch::apply;
    GlobalEvents(planner::global::Page),"global_calendar_events",false,planner::global::list;
    GlobalChange(planner::global::Command),"manage_global_event",true,planner::global::manage;
    CalendarSubscriptions(Empty),"my_calendar_subscriptions",false,planner::subscriptions::list;
    SaveSubscription(planner::subscriptions::Save),"save_calendar_subscription",true,planner::subscriptions::save;
    RevokeSubscription(planner::subscriptions::Revoke),"revoke_calendar_subscription",true,planner::subscriptions::revoke;
    ExportCalendar(planner::Export),"export_my_calendar",false,planner::export;
    ImportCalendar(planner::personal::Import),"import_my_calendar",true,planner::personal::import;
    CreateSeries(planner::personal::Create),"create_my_personal_event_series",true,planner::personal::create;
    CancelSeries(planner::personal::Cancel),"cancel_my_future_personal_events",true,planner::personal::cancel;
    DeliveryOptions(Empty),"delivery_preferences",false,channels::preferences;
    SaveDeliveryOptions(Update<channels::Settings>),"save_delivery_preferences",true,channels::save;
    Devices(Empty),"my_push_devices",false,channels::devices::list;
    Register(channels::devices::Registration),"register_push_device",true,channels::devices::register;
    RemoveDevice(channels::devices::Removal),"remove_push_device",true,channels::devices::remove;
    Refresh(Empty),"refresh_my_notifications",true,channels::reminders::refresh;
    Inbox(inbox::Page),"notification_inbox",false,inbox::page;
    Mark(inbox::Mark),"mark_notifications",true,inbox::mark;
    Quiet(Empty),"attention_preferences",false,attention::read;
    SaveQuiet(Update<attention::Quiet>),"save_attention_preferences",true,attention::save;
    Approve(series::write::Approve),"approve_invoice_exception",true,series::write::approve;
    Entry(series::write::Entry),"approve_invoice_series_entry",true,series::write::entry;
    Proposal(series::write::Proposal),"propose_invoice_series_correction",true,series::write::propose;
    RevokeException(series::write::RevokeException),"revoke_invoice_exception",true,series::write::revoke_exception;
    RevokeEntry(series::write::RevokeEntry),"revoke_invoice_series_entry",true,series::write::revoke_entry;
    Withdraw(series::write::Withdraw),"withdraw_invoice_series_correction",true,series::write::withdraw;
    Accept(series::write::Accept),"acknowledge_invoice_series_correction",true,series::write::accept;
    Dispute(series::write::Dispute),"dispute_invoice_series_correction",true,series::write::dispute;
    Payment(series::write::Payment),"record_invoice_series_repayment",true,series::write::repay;
    Void(series::write::Void),"void_invoice_series_repayment",true,series::write::void;
    ExceptionOptions(series::Exception),"invoice_exception_options",false,series::exception;
    Exceptions(Empty),"my_invoice_exceptions",false,series::exceptions;
    SeriesOptions(series::Claim),"invoice_series_options",false,series::options;
    SeriesRecords(series::Scope),"invoice_series_records",false,series::records;
    Corrections(series::Corrections),"invoice_series_corrections",false,series::corrections;
    Invitations(invitations::Page),"calendar_invitations",false,invitations::list;
    Recipients(invitations::Search),"calendar_invitation_recipients",false,invitations::recipients;
    Invite(invitations::Invite),"set_calendar_invitation",true,invitations::invite;
    Reply(invitations::Reply),"reply_calendar_invitation",true,invitations::reply;
    Preferences(Empty),"notification_preferences",false,preferences;
    Update(Update<BTreeMap<String,bool>>),"save_notification_preferences",true,update;
    Channels(Empty),"notification_channel_preferences",false,channels;
    Delivery(Update<BTreeMap<String,BTreeMap<String,bool>>>),"save_notification_channel_preferences",true,delivery;
    Colors(Empty),"get_my_calendar_color_preferences",false,colors;
    Palette(Palette),"save_my_calendar_color_preferences",true,palette;
    Mine(availability::Window),"my_availability",false,availability::mine;
    Shared(availability::Window),"shared_availability",false,availability::shared;
    Save(availability::Input),"save_lecturer_availability",true,availability::save;
    Remove(availability::Delete),"remove_lecturer_availability",true,availability::remove;
}
const GROUPS: [&str; 6] = [
    "chat",
    "forum",
    "job_updates",
    "reminders",
    "events",
    "invoices",
];
async fn preferences(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let Some(row)=sqlx::query("select chat,forum,job_updates,reminders,events,invoices,version from private.personal_notifications")
        .fetch_optional(db).await? else{return Ok(Value::Null)};
    let mut result = json!({"version":row.try_get::<i32,_>("version")?});
    for group in GROUPS {
        result[group] = json!(row.try_get::<bool, _>(group)?)
    }
    Ok(result)
}
async fn update(db: &mut PgConnection, input: Update<BTreeMap<String, bool>>) -> Result<Value> {
    let payload = input.p_payload;
    if payload.keys().any(|k| !GROUPS.contains(&k.as_str()))
        || GROUPS[..4].iter().any(|k| !payload.contains_key(*k))
    {
        return Err(BAD);
    }
    let version = input.p_expected_version;
    let (events,invoices):(bool,bool)=sqlx::query_as("select events,invoices from private.personal_write_notifications where version=$1 for update")
        .bind(version).fetch_optional(&mut *db).await?.ok_or(STALE)?;
    let changed=sqlx::query("update private.personal_write_notifications set chat=$1,forum=$2,job_updates=$3,reminders=$4,
        events=$5,invoices=$6,version=$7,updated_at=$8::text::timestamptz,last_refresh_at=null where version=$9")
        .bind(payload["chat"]).bind(payload["forum"]).bind(payload["job_updates"]).bind(payload["reminders"])
        .bind(payload.get("events").copied().unwrap_or(events)).bind(payload.get("invoices").copied().unwrap_or(invoices))
        .bind(version.checked_add(1).ok_or(BAD)?).bind(utc(Timestamp::now())).bind(version).execute(&mut *db).await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    preferences(db, Empty {}).await
}
const CHANNELS: [&str; 2] = ["email", "push"];
fn categories(name: &str) -> impl Iterator<Item = &'static str> {
    [
        "chat",
        "forum",
        "job_updates",
        "assignments",
        "courses",
        "events",
        "invoices",
        "reminders",
        "announcements",
        "other",
    ]
    .into_iter()
    .chain((name == "email").then_some("company_orders"))
}
async fn channels(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let row=sqlx::query_as::<_,(Option<String>,Option<i32>)>("select delivery_channels::text,delivery_channels_version from private.personal_notifications")
        .fetch_optional(db).await?.unwrap_or_default();
    let stored: Value =
        serde_json::from_str(row.0.as_deref().unwrap_or("{}")).map_err(|_| INVALID)?;
    let mut result = json!({"version":row.1.unwrap_or(0),"channels":{}});
    for channel in CHANNELS {
        for name in categories(channel) {
            result["channels"][channel][name] =
                json!(stored[channel][name].as_bool().unwrap_or(true));
        }
    }
    Ok(result)
}
type Delivery = BTreeMap<String, BTreeMap<String, bool>>;
async fn delivery(db: &mut PgConnection, input: Update<Delivery>) -> Result<Value> {
    let version = input.p_expected_version;
    let config = input.p_payload;
    if version < 0 || config.len() != 2 {
        return Err(BAD);
    }
    for channel in CHANNELS {
        let selected = config.get(channel).ok_or(BAD)?;
        if selected.len() != categories(channel).count()
            || categories(channel).any(|k| !selected.contains_key(k))
        {
            return Err(BAD);
        }
    }
    let changed = sqlx::query(
        "update private.personal_write_notifications set delivery_channels=$1::text::jsonb,
        delivery_channels_version=$2 where delivery_channels_version=$3",
    )
    .bind(serde_json::to_string(&config).map_err(|_| BAD)?)
    .bind(version.checked_add(1).ok_or(BAD)?)
    .bind(version)
    .execute(db)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(STALE);
    }
    Ok(json!({"channels":config,"version":version+1}))
}
const COLORS: [&str; 7] = [
    "#DCE9F8", "#E1EDDA", "#FFF0C5", "#F8E2D3", "#E6E0F0", "#F5DDE7", "#DFE6EA",
];
async fn colors(db: &mut PgConnection, _: Empty) -> Result<Value> {
    let (personal, assignment, customer, version) =
        sqlx::query_as::<_, (String, String, String, i32)>(
            "select personal_event_color,assignment_event_color,
        customer_event_color,version from private.personal_colors",
        )
        .fetch_optional(db)
        .await?
        .unwrap_or_else(|| (COLORS[0].into(), COLORS[0].into(), COLORS[0].into(), 0));
    Ok(
        json!({"personal_event_color":personal,"assignment_event_color":assignment,"customer_event_color":customer,"version":version}),
    )
}
async fn palette(db: &mut PgConnection, p: Palette) -> Result<Value> {
    let previous = p.p_expected_version;
    if previous < 0
        || [
            &p.p_personal_event_color,
            &p.p_assignment_event_color,
            &p.p_customer_event_color,
        ]
        .iter()
        .any(|c| !COLORS.contains(&c.as_str()))
    {
        return Err(BAD);
    }
    let query = if previous == 0 {
        "insert into private.personal_write_colors(user_id,personal_event_color,assignment_event_color,customer_event_color,version)
            values(auth.uid(),$1,$2,$3,1)"
    } else {
        "update private.personal_write_colors set personal_event_color=$1,assignment_event_color=$2,customer_event_color=$3,version=$4,
            updated_at=$5::text::timestamptz where version=$6"
    };
    let mut statement = sqlx::query(query)
        .bind(p.p_personal_event_color)
        .bind(p.p_assignment_event_color)
        .bind(p.p_customer_event_color);
    if previous > 0 {
        statement = statement
            .bind(previous.checked_add(1).ok_or(BAD)?)
            .bind(utc(Timestamp::now()))
            .bind(previous)
    }
    if statement.execute(&mut *db).await?.rows_affected() != 1 {
        return Err(STALE);
    }
    colors(db, Empty {}).await
}
