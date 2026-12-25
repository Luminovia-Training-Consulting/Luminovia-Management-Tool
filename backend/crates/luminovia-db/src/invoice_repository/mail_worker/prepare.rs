use super::super::InvoiceRepository;
use super::*;
use jiff::civil::Time;
use serde_json::Value;

async fn facts(
    db: &mut PgConnection,
    now: jiff::Timestamp,
    internal: bool,
) -> Result<Option<Value>> {
    use super::super::{period::stamp, reminder_sources::contract_due};
    let Some(row) = crate::invoice_repository::projection_dao::relay_recipient()
        .row_optional(db)
        .await?
    else {
        return Ok(None);
    };
    // Keep scoped role names local to this worker. Only the two policy
    // decisions are passed on to recipient filtering.
    let roles: Vec<String> = row.try_get("recipient_roles")?;
    let explicit = row.try_get::<Option<bool>, _>("email_enabled")? == Some(true);
    let enabled = if internal {
        email_enabled(explicit, row.try_get("version")?, operational(&roles))
    } else {
        explicit
    };
    let mut n = json!({
        "email_enabled": enabled,
        "participant": !roles.is_empty() && roles.iter().all(|role| role == "participant")
    });
    for key in [
        "id",
        "user_id",
        "resource_id",
        "kind",
        "locale",
        "email",
        "assignment_change_state",
        "time_zone",
        "quiet_start",
        "quiet_end",
        "academy_release_commit",
        "release_commit",
        "licence",
    ] {
        n[key] = json!(row.try_get::<Option<&str>, _>(key)?);
    }
    for key in [
        "has_preferences",
        "chat",
        "events",
        "invoices",
        "reminders",
        "forum",
        "job_updates",
        "owner_invoice",
        "unmuted",
        "mail_duplicate",
        "push_duplicate",
    ] {
        n[key] = json!(row.try_get::<Option<bool>, _>(key)?);
    }
    n["delivery_channels"] = match row.try_get::<Option<&str>, _>("delivery_channels")? {
        Some(raw) => serde_json::from_str(raw).map_err(|_| INVALID)?,
        None => Value::Null,
    };
    let future = |key: &str, missing: bool| -> Result<bool> {
        match row.try_get::<Option<&str>, _>(key)? {
            None => Ok(missing),
            Some("infinity") => Ok(true),
            Some("-infinity") => Ok(false),
            Some(raw) => Ok(stamp(raw)? > now),
        }
    };
    n["upcoming"] = json!(future("reminder_start", false)?);
    n["available"] =
        json!(row.try_get::<bool, _>("published_offer")? && future("offer_deadline", true)?);
    n["expiring"] = json!(contract_due(
        now,
        row.try_get("contract_start_at")?,
        row.try_get("contract_expires_at")?
    )?);
    Ok(Some(n))
}
fn quiet(now: jiff::Timestamp, n: &Value) -> Result<Option<String>> {
    let (Some(zone), Some(start), Some(end)) = (
        n["time_zone"].as_str(),
        n["quiet_start"].as_str(),
        n["quiet_end"].as_str(),
    ) else {
        return Ok(None);
    };
    let begin = start.parse::<Time>().map_err(|_| INVALID)?;
    let until = end.parse::<Time>().map_err(|_| INVALID)?;
    let zone = jiff::tz::TimeZone::get(zone).map_err(|_| INVALID)?;
    let local_time = zone.to_datetime(now);
    let local = local_time.time();
    let days = if begin < until {
        if local < begin || local >= until {
            return Ok(None);
        }
        0
    } else if local >= begin {
        1
    } else if local < until {
        0
    } else {
        return Ok(None);
    };
    let mut date = local_time.date();
    if days == 1 {
        date = date.tomorrow().map_err(|_| INVALID)?
    }
    // The old relay resolved repeated hours to the later instant and
    // advanced nonexistent wall times by the length of the DST gap.
    let resume = zone
        .to_ambiguous_timestamp(date.to_datetime(until))
        .later()
        .map_err(|_| INVALID)?;
    let earliest = now
        .checked_add(jiff::SignedDuration::from_secs(60))
        .map_err(|_| INVALID)?;
    Ok(Some(super::super::period::utc(resume.max(earliest))))
}
fn endpoint(s: &str) -> bool {
    if !(20..=2048).contains(&s.chars().count()) {
        return false;
    }
    let Some((host, path)) = s.strip_prefix("https://").and_then(|v| v.split_once('/')) else {
        return false;
    };
    matches!(
        host,
        "fcm.googleapis.com" | "updates.push.services.mozilla.com" | "web.push.apple.com"
    ) && !path.is_empty()
        && !path
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '\\'))
}
async fn device(db: &mut PgConnection, out: &mut Value) -> Result<bool> {
    let Some(row) = crate::invoice_repository::projection_dao::relay_device()
        .row_optional(db)
        .await?
    else {
        return Ok(false);
    };
    let url: &str = row.try_get("endpoint")?;
    if !endpoint(url) {
        return Ok(false);
    }
    out["device_token"] = json!(row.try_get::<&str, _>("device_token")?);
    out["subscription"] = json!({"endpoint":url,"keys":{"p256dh":row.try_get::<&str,_>("p256dh")?,"auth":row.try_get::<&str,_>("auth_secret")?}});
    Ok(true)
}
async fn heading(db: &mut PgConnection, n: &Value, out: &mut Value) -> Result<()> {
    if let Some((title, job)) = crate::invoice_repository::projection_dao::relay_heading()
        .record_optional::<(String, Option<String>)>(db)
        .await?
    {
        out["course_heading"] = json!(
            title
                .trim_matches(' ')
                .chars()
                .take(200)
                .collect::<String>()
        );
        if let Some(key) = job {
            out["course_job_id"] = json!(key)
        }
        if n["kind"] == "assignment_change" {
            out["assignment_change"] =
                json!({"id":n["resource_id"],"state":n["assignment_change_state"]})
        }
    }
    Ok(())
}

async fn fail_prepare(
    db: &mut PgConnection,
    push: bool,
    now: jiff::Timestamp,
) -> Result<Option<Value>> {
    let event = push.then(super::super::request_keys::fresh).transpose()?;
    super::transition_dao::fail_prepared(
        db,
        super::super::period::utc(now),
        "prepare_failed",
        event,
    )
    .await?;
    Ok(None)
}

pub async fn prepare_notification_email(
    tx: &mut Tx<'_>,
    installation: &str,
    key: &str,
    token: &str,
    reader: &InvoiceRepository,
) -> Result<Option<Value>> {
    prepare(tx, installation, key, token, reader, false).await
}
pub async fn prepare_notification_push(
    tx: &mut Tx<'_>,
    installation: &str,
    key: &str,
    token: &str,
    reader: &InvoiceRepository,
) -> Result<Option<Value>> {
    prepare(tx, installation, key, token, reader, true).await
}

async fn prepare(
    db: &mut PgConnection,
    installation: &str,
    key: &str,
    token: &str,
    reader: &InvoiceRepository,
    push: bool,
) -> Result<Option<Value>> {
    let internal = scope(
        db,
        installation,
        if push {
            "prepare_push"
        } else {
            "prepare_email"
        },
        Some(key),
        Some(token),
    )
    .await?;
    if !internal && (push || !academy_mail_enabled(db).await?) {
        return Err(DENIED);
    }
    let Some(delivery) = lock_delivery(db, push).await? else {
        return Ok(None);
    };
    if !delivery.active("leased") {
        return Ok(None);
    }
    let attempts = delivery.attempts;
    let now = delivery.now;
    let n = match facts(db, now, internal).await {
        Ok(value) => value.unwrap_or(Value::Null),
        Err(ReadError::Invalid) => return fail_prepare(db, push, now).await,
        Err(error) => return Err(error),
    };
    let mut out = json!({"id":id(key)?,"lease_token":id(token)?});
    if !recipient::allowed(&n, internal, push) {
        let event = push.then(super::super::request_keys::fresh).transpose()?;
        super::transition_dao::suppress(db, super::super::period::utc(now), event).await?;
        return Ok(None);
    }
    let target_ok = match recipient::target(db, reader, &n, &mut out, push).await {
        Ok(ok) => ok,
        Err(ReadError::Invalid) => return fail_prepare(db, push, now).await,
        Err(error) => return Err(error),
    };
    if !target_ok || (push && !device(db, &mut out).await?) {
        let event = push.then(super::super::request_keys::fresh).transpose()?;
        super::transition_dao::suppress(db, super::super::period::utc(now), event).await?;
        return Ok(None);
    }
    let quiet_until = match quiet(now, &n) {
        Ok(until) => until,
        Err(ReadError::Invalid) => return fail_prepare(db, push, now).await,
        Err(error) => return Err(error),
    };
    if let Some(until) = quiet_until {
        super::outbox::dao::defer(db, push, until, attempts.saturating_sub(1).max(0)).await?;
        return Ok(None);
    }
    let Some(locale) = n["locale"].as_str().and_then(|v| v.split('-').next()) else {
        return fail_prepare(db, push, now).await;
    };
    out["locale"] = json!(locale);
    if !push {
        out["kind"] = n["kind"].clone();
        out["recipient"] = n["email"].clone();
        out["message_id"] = json!(format!(
            "<luminovia-notification.{}@luminovia.org>",
            id(key)?
        ));
        if let Ok(bytes) = reader
            .public_branding("/rest/v1/rpc/academy_public_branding", b"")
            .await
            && let Ok(brand) = serde_json::from_slice::<Value>(&bytes)
        {
            if let Some(name) = brand
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                out["brand_name"] = json!(name);
            }
            if let Some(short) = brand
                .get("short_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                out["brand_short_name"] = json!(short);
            }
        }
        heading(db, &n, &mut out).await?;
    }
    super::outbox::dao::send(db, push, after(now, 300)?).await?;
    Ok(Some(out))
}

pub async fn authorize_academy_notification_email(
    tx: &mut Tx<'_>,
    installation: &str,
    key: &str,
    token: &str,
    recipient: &str,
    transport_version: i32,
    reader: &InvoiceRepository,
) -> Result<bool> {
    if scope(tx, installation, "authorize_email", Some(key), Some(token)).await? {
        return Ok(false);
    }
    let Some(delivery) = lock_delivery(tx, false).await? else {
        return Ok(false);
    };
    if !delivery.active("sending") || delivery.authorized || !delivery.release_bound {
        return Ok(false);
    }
    let config = crate::invoice_repository::projection_dao::relay_config_by_version_list()
        .record_optional::<(i32, Option<bool>, Option<bool>)>(tx)
        .await?;
    if config != Some((transport_version, Some(true), Some(true))) {
        return Ok(false);
    }
    let now = delivery.now;
    let Some(n) = facts(tx, now, false).await? else {
        return Ok(false);
    };
    let mut out = json!({});
    if n["email"] != recipient
        || !recipient::allowed(&n, false, false)
        || quiet(now, &n)?.is_some()
        || !recipient::target(tx, reader, &n, &mut out, false).await?
    {
        return Ok(false);
    }
    Ok(
        crate::invoice_repository::mutation_dao::update_relay_email(tx, now.to_string())
            .await?
            .rows_affected()
            == 1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_quiet_hours_fail_deterministically() {
        let now = jiff::Timestamp::from_second(1_766_688_000).unwrap();
        let bad_zone = json!({
            "time_zone": "Invalid/Zone",
            "quiet_start": "22:00",
            "quiet_end": "07:00"
        });
        assert!(matches!(quiet(now, &bad_zone), Err(ReadError::Invalid)));
        let bad_time = json!({
            "time_zone": "UTC",
            "quiet_start": "99:99",
            "quiet_end": "07:00"
        });
        assert!(matches!(quiet(now, &bad_time), Err(ReadError::Invalid)));
    }
}
