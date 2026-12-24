//! Self-service notification and calendar settings. Bind the actual actor
//! from the verified session, use column-specific optimistic revisions.
use super::{InvoiceRepository, InvoiceSession, ReadError, arguments, period::utc};
use jiff::Timestamp;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
pub(crate) mod attention;
pub(crate) mod availability;
mod calendar_dao;
mod calendar_effects;
pub use calendar_dao::{CalendarCommand, calendar_hooks};
pub(crate) mod channels;
mod dao;
pub(crate) mod inbox;
pub(crate) mod invitations;
pub use invitations::invitation_edit_activity_hooks;
pub(crate) mod planner;
pub(crate) mod series;
pub(super) mod statement;
type Result<T> = std::result::Result<T, ReadError>;
const BAD: ReadError = ReadError::BadRequest;
const STALE: ReadError = ReadError::Conflict;
const INVALID: ReadError = ReadError::Invalid;

#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "PreferencesEmptyInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Empty {}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveDeliveryPreferencesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveDeliveryInput {
    p_payload: channels::Settings,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SaveAttentionPreferencesInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveAttentionInput {
    p_payload: attention::Quiet,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveNotificationPreferencesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveNotificationPreferencesInput {
    p_payload: BTreeMap<String, bool>,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveNotificationChannelPreferencesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveNotificationChannelPreferencesInput {
    p_payload: Delivery,
    p_expected_version: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "SaveMyCalendarColorPreferencesInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Palette {
    p_expected_version: i32,
    p_personal_event_color: String,
    p_assignment_event_color: String,
    p_customer_event_color: String,
}
super::api_routes::api_routes! {
    PERSONAL_ROUTES, PersonalRequest, personal;
    Statement(statement::Input),"finance_statement",false,statement::read;
    CalendarWindow(planner::window::Page),"personal_calendar_window",false,planner::window::page;
    CalendarStart(planner::window::First),"calendar_assignment_start",false,planner::window::first;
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
    SaveDeliveryOptions(SaveDeliveryInput),"save_delivery_preferences",true,channels::save;
    Devices(Empty),"my_push_devices",false,channels::devices::list;
    Register(channels::devices::Registration),"register_push_device",true,channels::devices::register;
    RemoveDevice(channels::devices::Removal),"remove_push_device",true,channels::devices::remove;
    Refresh(Empty),"refresh_my_notifications",true,channels::reminders::refresh;
    Inbox(inbox::Page),"notification_inbox",false,inbox::page;
    Mark(inbox::Mark),"mark_notifications",true,inbox::mark;
    Quiet(Empty),"attention_preferences",false,attention::read;
    SaveQuiet(SaveAttentionInput),"save_attention_preferences",true,attention::save;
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
    Update(SaveNotificationPreferencesInput),"save_notification_preferences",true,update;
    Channels(Empty),"notification_channel_preferences",false,channels;
    Delivery(SaveNotificationChannelPreferencesInput),"save_notification_channel_preferences",true,delivery;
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
    let Some(row) = crate::invoice_repository::projection_dao::personal_notifications()
        .row_optional(db)
        .await?
    else {
        return Ok(Value::Null);
    };
    let mut result = json!({"version":row.try_get::<i32,_>("version")?});
    for group in GROUPS {
        result[group] = json!(row.try_get::<bool, _>(group)?)
    }
    Ok(result)
}
async fn update(db: &mut PgConnection, input: SaveNotificationPreferencesInput) -> Result<Value> {
    let payload = input.p_payload;
    if payload.keys().any(|k| !GROUPS.contains(&k.as_str()))
        || GROUPS[..4].iter().any(|k| !payload.contains_key(*k))
    {
        return Err(BAD);
    }
    let version = input.p_expected_version;
    let changed = dao::notifications(
        db,
        &payload,
        version,
        version.checked_add(1).ok_or(BAD)?,
        utc(Timestamp::now()),
    )
    .await?;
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
    let row =
        crate::invoice_repository::projection_dao::personal_notifications_by_delivery_channels()
            .record_optional::<(Option<String>, Option<i32>)>(db)
            .await?
            .unwrap_or_default();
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
async fn delivery(
    db: &mut PgConnection,
    input: SaveNotificationChannelPreferencesInput,
) -> Result<Value> {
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
    let changed = crate::invoice_repository::mutation_dao::set_delivery_channels(
        db,
        serde_json::to_string(&config).map_err(|_| BAD)?,
        version.checked_add(1).ok_or(BAD)?,
        version,
    )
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
        crate::invoice_repository::projection_dao::personal_colors()
            .record_optional::<(String, String, String, i32)>(db)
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
    if dao::colors(
        db,
        p,
        previous.checked_add(1).ok_or(BAD)?,
        utc(Timestamp::now()),
    )
    .await?
    .rows_affected()
        != 1
    {
        return Err(STALE);
    }
    colors(db, Empty {}).await
}
