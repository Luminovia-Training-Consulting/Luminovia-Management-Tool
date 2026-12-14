use super::*;
use jiff::{SignedDuration, Timestamp};
fn default_limit() -> i32 {
    40
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    p_from: Option<String>,
    p_to: Option<String>,
    #[serde(default)]
    p_action: String,
    #[serde(default)]
    p_search: String,
    p_before_at: Option<String>,
    p_before_id: Option<String>,
    #[serde(default = "default_limit")]
    p_limit: i32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Export {
    p_from: String,
    p_to: String,
    p_action: String,
    p_search: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clear {
    p_confirm: bool,
}
pub(super) async fn clear(db: &mut PgConnection, q: Clear) -> Result<Value> {
    sqlx::query("select id from private.oversight_actor where can_clear")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    if !q.p_confirm {
        return Err(BAD);
    }
    // The owner-backed view confines the delete
    // to the administration journal. The underlying audit log stays intact.
    sqlx::query("lock table private.oversight_write_activity in share row exclusive mode")
        .execute(&mut *db)
        .await?;
    sqlx::query("select id from private.oversight_actor where can_clear")
        .fetch_optional(&mut *db)
        .await?
        .ok_or(DENIED)?;
    // Read committed ensures the snapshot follows the journal lock even
    // if a relay committed its batch while this clear was waiting.
    if sqlx::query_scalar::<_, bool>(
        "select to_regclass('private.auth_clear_receipts') is not null",
    )
    .fetch_one(&mut *db)
    .await?
    {
        if !sqlx::query_scalar::<_, bool>(crate::auth_event_clear::CONSUME)
            .fetch_one(&mut *db)
            .await?
        {
            return Err(DENIED);
        }
    }
    let removed = sqlx::query("delete from private.oversight_write_activity where id is not null")
        .execute(db)
        .await?
        .rows_affected();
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
    let (legacy, can_clear, now): (bool, bool, String) = sqlx::query_as(
        "select legacy,can_clear,now()::text from private.oversight_actor where legacy or activity",
    )
    .fetch_optional(&mut *db)
    .await?
    .ok_or(DENIED)?;
    let actions = actions::allowed(legacy);
    let to = q.p_to.map(timestamp).transpose()?.unwrap_or(stamp(&now)?);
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
    let floor = crate::invoice_repository::period::deadline(stamp(&now)?, -720 * 3600)?;
    sqlx::query("select set_config('luminovia.audit_floor',$1,true)")
        .bind(floor)
        .execute(&mut *db)
        .await?;
    let mut rows=sqlx::query("select e.id::text,e.display_name,e.action,e.resource_id::text,e.created_at::text,e.resource_kind::text,to_jsonb(e.changed_fields)::text as changed_fields
 from private.oversight_activity e where e.action=any($1::text[]) and e.created_at>=$2::text::timestamptz and e.created_at<$3::text::timestamptz
 and ($4='' or e.action=$4) and ($5='' or strpos(lower(e.action),lower($5))>0 or strpos(lower(e.display_name),lower($5))>0 or strpos(e.resource_id::text,lower($5))>0)
 and ($6::text is null or (e.created_at,e.id)<($6::text::timestamptz,$7::text::uuid))
 order by e.created_at desc,e.id desc limit $8")
 .bind(&actions).bind(utc(from)).bind(utc(to)).bind(q.p_action).bind(q.p_search).bind(before.map(utc)).bind(key).bind(q.p_limit+1)
 .fetch_all(&mut *db).await?;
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
        let facts:Vec<(String,String,String)>=sqlx::query_as("select id::text,amount::text,currency::text from private.oversight_payments where id=any($1::text[]::uuid[]) and amount is not null and currency is not null")
 .bind(&ids).fetch_all(db).await?;
        for (key, amount, currency) in facts {
            payments.insert(key, json!({"amount":amount,"currency":currency}));
        }
    }
    let mut items = Vec::new();
    for r in rows {
        let key = text(&r, "id")?;
        let mut data = json!({"id":key,"actor_name":optional(&r,"display_name")?.unwrap_or_default(),"action":text(&r,"action")?,
 "resource_id":optional(&r,"resource_id")?,"created_at":at(&r,"created_at")?});
        if let Some(kind) = optional(&r, "resource_kind")? {
            data["resource_kind"] = json!(kind)
        }
        if let Some(changes) = optional(&r, "changed_fields")? {
            let changes: Value = serde_json::from_str(&changes).map_err(|_| INVALID)?;
            if !changes.is_null() {
                data["changed_fields"] = changes
            }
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
