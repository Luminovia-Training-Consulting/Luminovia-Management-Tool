use super::*;
use std::collections::BTreeMap;
#[derive(Deserialize)]
#[cfg_attr(feature = "ts-bindings", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts-bindings", ts(rename = "CompanyCourseWebhookListInput"))]
#[serde(deny_unknown_fields)]
pub(crate) struct Company {
    p_organisation: String,
}

fn current(s: &CompanyScope, r: &PgRow) -> Result<bool> {
    let epoch = r.try_get::<Option<i32>, _>("premium_version")?;
    let release = r.try_get::<Option<&str>, _>("academy_release_commit")?;
    Ok(if s.internal {
        release.is_none() && (epoch.is_none() || (s.premium && s.epoch == epoch))
    } else {
        epoch.is_none() && release.is_some() && release == s.release.as_deref()
    })
}
fn delivery(s: &CompanyScope, r: &PgRow, active: bool) -> Result<Value> {
    let mut state = text(r, "state")?;
    let attempts = r.try_get::<i32, _>("attempts")?;
    let occurred = text(r, "occurred_at")?;
    if state == "pending" {
        if !active || !current(s, r)? {
            state = "cancelled"
        } else if stamp(text(r, "available_at")?)? <= s.now
            && (attempts >= 5
                || stamp(occurred)?
                    < s.now
                        .checked_sub(SignedDuration::from_hours(24))
                        .map_err(|_| INVALID)?)
        {
            state = "failed"
        }
    }
    Ok(
        json!({"id":text(r,"id")?,"event_id":text(r,"event_id")?,"event_type":text(r,"event_type")?,
        "occurred_at":instant(occurred)?,"attempts":attempts,"state":state}),
    )
}

pub(super) async fn list(db: &mut PgConnection, p: Company) -> Result<Value> {
    let s = CompanyScope::load(db, &p.p_organisation, true, false).await?;
    let rows = bounded(listing_dao::hooks(db).await?)?;
    let mut ordered = Vec::new();
    for row in rows {
        ordered.push((s.active(&row)?, row));
    }
    ordered.sort_by_key(|(active, _)| !*active);
    ordered.truncate(100);
    let mut subscriptions = BTreeMap::new();
    let mut keys = Vec::new();
    for (active, r) in &ordered {
        let key = text(r, "id")?.to_owned();
        subscriptions.insert(key.clone(), (*active, Vec::new()));
        keys.push(key);
    }
    if keys.is_empty() {
        return Ok(json!([]));
    }
    let since = utc(s
        .now
        .checked_sub(SignedDuration::from_hours(30 * 24))
        .map_err(|_| INVALID)?);
    // Select ten newest records per subscription, then apply the public
    // ascending ID tie-break to that set, as in the original API.
    let events = listing_dao::events(db, keys, since).await?;
    for r in events {
        let (active, entries) = subscriptions
            .get_mut(text(&r, "subscription_id")?)
            .ok_or(INVALID)?;
        entries.push(delivery(&s, &r, *active)?);
    }
    let mut items = Vec::new();
    for (active, r) in ordered {
        let key = text(&r, "id")?;
        let (_, deliveries) = subscriptions.remove(key).ok_or(INVALID)?;
        let mut item = json!({"id":key,"active":active,"integration_label":text(&r,"label")?,"destination":text(&r,"destination")?,
            "premium_events":flag(&r,"premium_events")?,"created_at":instant(text(&r,"created_at")?)?,"deliveries":deliveries});
        if flag(&r, "accounting_events")? {
            item["accounting_events"] = json!(true);
        }
        items.push(item);
    }
    Ok(Value::Array(items))
}
