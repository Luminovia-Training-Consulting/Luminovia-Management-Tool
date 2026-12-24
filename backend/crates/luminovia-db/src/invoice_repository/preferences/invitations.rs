//! Calendar invitations are bound to an exact event version. Retries may
//! confirm the same revision but never resurrect a withdrawn invitation.
use super::{
    super::{
        parse_uuid_bytes,
        period::{bounded, stamp},
        records::instant,
    },
    *,
};
mod wire_read_dao;
pub use wire_read_dao::invitation_edit_activity_hooks;
const DENIED: ReadError = ReadError::Denied;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CalendarInvitationsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_event_id: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_event_version: Option<i32>,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_after_at: Option<String>,
    #[cfg_attr(feature = "ts-bindings", ts(optional))]
    p_after_id: Option<String>,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "CalendarInvitationRecipientsInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    p_event_id: String,
    p_event_version: i32,
    p_search: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "SetCalendarInvitationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Invite {
    p_event_id: String,
    p_event_version: i32,
    p_user_code: String,
    p_invited: bool,
    p_expected_revision: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ReplyCalendarInvitationInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Reply {
    p_event_id: String,
    p_event_version: i32,
    p_response: String,
    p_expected_revision: i32,
}
fn valid(id: &str) -> Result<()> {
    parse_uuid_bytes(id).map(|_| ()).map_err(|_| BAD)
}
fn repeat(previous: i32, expected: i32) -> bool {
    previous == expected || Some(previous) == expected.checked_add(1)
}
async fn require_event(db: &mut PgConnection, id: &str, version: i32, manage: bool) -> Result<()> {
    valid(id)?;
    if manage {
        wire_read_dao::manager(db).await?.ok_or(DENIED)?;
    }
    let end = wire_read_dao::event_end(db, id, version).await?;
    if end
        .as_deref()
        .map(stamp)
        .transpose()?
        .is_none_or(|t| t <= Timestamp::now())
    {
        return Err(if manage { STALE } else { DENIED });
    }
    Ok(())
}
pub(super) async fn list(db: &mut PgConnection, page: Page) -> Result<Value> {
    if page.p_after_at.is_some() != page.p_after_id.is_some()
        || page.p_after_at.is_some()
            && (page.p_event_id.is_some() || page.p_event_version.is_some())
    {
        return Err(BAD);
    }
    if let Some(version) = page.p_event_version {
        let id = page.p_event_id.ok_or(BAD)?;
        require_event(db, &id, version, true).await?;
        let rows = bounded(wire_read_dao::roster(db, &id, version).await?)?;
        return Ok(Value::Array(rows.into_iter().map(|(code,name,revision,response,withdrawn)|json!({
            "user_code":code,"name":name,"revision":revision,"response":response,"withdrawn":withdrawn})).collect()));
    }
    for id in [&page.p_event_id, &page.p_after_id].into_iter().flatten() {
        valid(id)?;
    }
    let after = page
        .p_after_at
        .map(|s| s.parse::<Timestamp>().map(utc).map_err(|_| BAD))
        .transpose()?;
    let rows = wire_read_dao::invites(
        db,
        utc(Timestamp::now()),
        page.p_event_id,
        after.zip(page.p_after_id),
    )
    .await?;
    let more = rows.len() > 50;
    let mut list = Vec::new();
    for row in rows.into_iter().take(50) {
        let s = |name: &str| row.try_get::<&str, _>(name);
        list.push(json!({"event_id":s("id")?,"event_version":row.try_get::<i32,_>("version")?,"title":s("title")?,
            "starts_at":instant(s("starts_at")?)?,"ends_at":instant(s("ends_at")?)?,"time_zone":s("time_zone")?,
            "revision":row.try_get::<i32,_>("revision")?,"response":s("response")?}));
    }
    let next = list
        .last()
        .filter(|_| more)
        .map(|v| json!({"at":v["starts_at"],"id":v["event_id"]}));
    Ok(json!({"items":list,"next_cursor":next}))
}
pub(super) async fn recipients(db: &mut PgConnection, q: Search) -> Result<Value> {
    let id = q.p_event_id;
    let version = q.p_event_version;
    require_event(db, &id, version, true).await?;
    if q.p_search.chars().count() > 120 {
        return Err(BAD);
    }
    let search = q.p_search.trim_matches(' ').to_lowercase();
    if search.chars().count() < 2 {
        return Ok(json!([]));
    }
    let mut values = Vec::new();
    let mut cursor: Option<(String, String)> = None;
    loop {
        let rows = wire_read_dao::eligible(db, &id, version, cursor).await?;
        for (code, name, revision) in &rows {
            if name.to_lowercase().contains(&search) {
                values.push(
                    json!({"user_code":code,"name":name,"revision":revision.unwrap_or_default()}),
                );
                if values.len() == 25 {
                    return Ok(Value::Array(values));
                }
            }
        }
        if rows.len() < 256 {
            break;
        }
        cursor = rows
            .into_iter()
            .next_back()
            .map(|(code, name, _)| (name, code));
    }
    Ok(Value::Array(values))
}
fn valid_code(code: &str) -> bool {
    let mut groups = code.split('-');
    groups.next() == Some("LV")
        && (0..5).all(|_| {
            groups
                .next()
                .is_some_and(|part| part.len() == 4 && part.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        && groups.next().is_none()
}
async fn notify(db: &mut PgConnection, event: &str, recipient: &str) -> Result<()> {
    let affected =
        wire_read_dao::touch_notice(db, recipient, event, &utc(Timestamp::now())).await?;
    if affected == 0 {
        crate::invoice_repository::notification_create::Notice::Invitation { user: recipient }
            .insert(db, event)
            .await?;
    }
    Ok(())
}
pub(super) async fn invite(db: &mut PgConnection, q: Invite) -> Result<Value> {
    let id = q.p_event_id;
    let version = q.p_event_version;
    let expected = q.p_expected_revision;
    let invite = q.p_invited;
    let code = q.p_user_code.trim_matches(' ').to_ascii_uppercase();
    if !valid_code(&code) || expected < 0 {
        return Err(BAD);
    }
    require_event(db, &id, version, true).await?;
    let (recipient, active, eligible) = wire_read_dao::person(db, &code).await?.ok_or(BAD)?;
    if invite && (!active || !eligible) {
        return Err(BAD);
    }
    let current = wire_read_dao::locked_edit(db, &id, version, &recipient).await?;
    if let Some((revision, withdrawn)) = current {
        if withdrawn != invite && repeat(revision, expected) {
            return Ok(json!(true));
        }
        if revision != expected {
            return Err(STALE);
        }
        if calendar_dao::invite(
            db,
            &id,
            version,
            expected,
            expected.checked_add(1).ok_or(BAD)?,
            calendar_dao::Invitation::Edit {
                recipient: &recipient,
                invite,
            },
        )
        .await?
            != 1
        {
            return Err(STALE);
        }
    } else {
        if !invite || expected != 0 {
            return Err(STALE);
        }
        // Serializable predicate locking protects the roster cap across concurrent additions.
        let roster = wire_read_dao::edit_roster(db, &id, version).await?;
        if roster >= 100 {
            return Err(BAD);
        }
        wire_read_dao::create_edit(db, &id, version, &recipient).await?;
    }
    if invite {
        notify(db, &id, &recipient).await?
    }
    Ok(json!(true))
}
pub(super) async fn reply(db: &mut PgConnection, q: Reply) -> Result<Value> {
    let id = q.p_event_id;
    let version = q.p_event_version;
    let expected = q.p_expected_revision;
    if expected < 1 || !matches!(q.p_response.as_str(), "accepted" | "tentative" | "declined") {
        return Err(BAD);
    }
    require_event(db, &id, version, false).await?;
    let (revision, response) = wire_read_dao::locked_reply(db, &id, version)
        .await?
        .ok_or(DENIED)?;
    if response == q.p_response && repeat(revision, expected) {
        return Ok(json!(true));
    }
    if revision != expected {
        return Err(STALE);
    }
    if calendar_dao::invite(
        db,
        &id,
        version,
        expected,
        expected.checked_add(1).ok_or(BAD)?,
        calendar_dao::Invitation::Reply(&q.p_response),
    )
    .await?
        != 1
    {
        return Err(STALE);
    }
    wire_read_dao::mark_seen(db, &id, &utc(Timestamp::now())).await?;
    Ok(json!(true))
}
