pub use wire_read_dao::auth_clear_signature;
mod wire_read_dao;
use super::*;
use jiff::{SignedDuration, Timestamp};
fn default_limit() -> i32 {
    40
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "AdminAuditEventsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    p_from: Option<String>,
    p_to: Option<String>,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_action: String,
    #[serde(default)]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<String>", optional))]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    #[cfg_attr(feature = "ts-bindings", ts(as = "Option<i32>", optional))]
    p_limit: i32,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "ExportAdminAuditEventsInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Export {
    p_from: String,
    p_to: String,
    p_action: String,
    p_search: String,
}
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "ts-bindings",
    ts(rename = "ClearAdministrationActivityInput")
)]
#[serde(deny_unknown_fields)]
pub(crate) struct Clear {
    p_confirm: bool,
}
pub(super) async fn clear(db: &mut PgConnection, q: Clear) -> Result<Value> {
    wire_read_dao::clear_actor(&mut *db).await?.ok_or(DENIED)?;
    if !q.p_confirm {
        return Err(BAD);
    }
    // The owner-backed view confines the delete
    // to the administration journal. The underlying audit log stays intact.
    wire_read_dao::lock_journal(db).await?;
    wire_read_dao::clear_actor(&mut *db).await?.ok_or(DENIED)?;
    // Read committed ensures the snapshot follows the journal lock even
    // if a relay committed its batch while this clear was waiting.
    if !wire_read_dao::consume(db).await? {
        return Err(DENIED);
    }
    let removed = wire_read_dao::clear_activity(db).await?.rows_affected();
    Ok(json!({"removed":removed}))
}
pub(super) async fn page(db: &mut PgConnection, q: Page) -> Result<Value> {
    query(db, q, false).await
}
pub(super) async fn export(db: &mut PgConnection, q: Export) -> Result<Value> {
    query(
        db,
        Page {
            p_from: Some(q.p_from),
            p_to: Some(q.p_to),
            p_action: q.p_action,
            p_search: q.p_search,
            p_before_at: None,
            p_before_id: None,
            p_limit: 1000,
        },
        true,
    )
    .await
}
fn timestamp(s: String) -> Result<Timestamp> {
    s.parse().map_err(|_| BAD)
}
async fn query(db: &mut PgConnection, q: Page, exporting: bool) -> Result<Value> {
    let (legacy, can_clear): (bool, bool) = wire_read_dao::actor(&mut *db).await?.ok_or(DENIED)?;
    let now = Timestamp::now();
    let actions = actions::allowed(legacy);
    let to = q.p_to.map(timestamp).transpose()?.unwrap_or(now);
    let from = match q.p_from {
        Some(s) => timestamp(s)?,
        None => to
            .checked_sub(SignedDuration::from_hours(720))
            .map_err(|_| BAD)?,
    };
    let before = q.p_before_at.map(timestamp).transpose()?;
    let key = q.p_before_id.as_deref().map(id).transpose()?;
    if from >= to
        || from.duration_until(to) > SignedDuration::from_hours(93 * 24 + 2)
        || (!q.p_action.is_empty() && !actions.contains(&q.p_action))
        || q.p_search.chars().count() > 160
        || (!exporting && !(1..=100).contains(&q.p_limit))
        || before.is_some() != key.is_some()
        || before.is_some_and(|s| s < from || s >= to)
    {
        return Err(BAD);
    }
    // An explicit historical range never extends the journal's visibility.
    // Keep the requested range in the response, including when it is empty.
    let floor = crate::invoice_repository::period::deadline(now, -720 * 3600)?;
    local_context!(&mut *db, "audit_floor" => floor).await?;
    let search = crate::invoice_repository::text_case::Case::term(db, &q.p_search).await?;
    let mut rows = wire_read_dao::Journal {
        actions: &actions,
        from: utc(from),
        to: utc(to),
        action: q.p_action,
        search,
        cursor: before.map(utc).zip(key),
        limit: (q.p_limit + 1) as u64,
    }
    .read_page(db)
    .await?;
    let more = rows.len() > q.p_limit as usize;
    if exporting && more {
        return Err(ReadError::TooLarge);
    }
    rows.truncate(q.p_limit as usize);
    let ids = rows
        .iter()
        .map(|r| text(r, "id"))
        .collect::<Result<Vec<_>>>()?;
    let mut payments = std::collections::HashMap::new();
    if !ids.is_empty() {
        let facts: Vec<(String, String, String)> = wire_read_dao::payments(db, &ids).await?;
        for (key, amount, currency) in facts {
            payments.insert(key, json!({"amount":amount,"currency":currency}));
        }
    }
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let key = text(&r, "id")?;
        let mut data = json!({"id":key,"actor_name":optional(&r,"display_name")?.unwrap_or_default(),"action":text(&r,"action")?,
 "resource_id":optional(&r,"resource_id")?,"created_at":at(&r,"created_at")?});
        if let Some(kind) = optional(&r, "resource_kind")? {
            data["resource_kind"] = json!(kind)
        }
        if let Some(changes) = r.try_get::<Option<Vec<Option<String>>>, _>("changed_fields")? {
            data["changed_fields"] = json!(changes);
        }
        if let Some(payment) = payments.remove(&key) {
            data["payment"] = payment
        }
        items.push(data);
    }
    if exporting {
        return Ok(
            json!({"format":"luminovia.audit.export","version":1,"items":items,"from":utc(from),"to":utc(to)}),
        );
    }
    let cursor = items
        .last()
        .filter(|_| more)
        .map(|row| json!({"at":row["created_at"],"id":row["id"]}));
    Ok(
        json!({"items":items,"has_more":more,"next_cursor":cursor,"from":utc(from),"to":utc(to),"actions":actions,"can_clear":can_clear}),
    )
}
