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
    let Some(row)=sqlx::query("select id::text,user_id::text,resource_id::text,kind,locale,email,assignment_change_state,
        time_zone,quiet_start::text,quiet_end::text,email_enabled,version,has_preferences,delivery_channels::text,
        chat,events,invoices,reminders,forum,job_updates,academy_release_commit,release_commit,licence,
        recipient_roles,owner_invoice,unmuted,mail_duplicate,push_duplicate,contract_start_at,contract_expires_at,
        reminder_start::text,published_offer,offer_deadline::text from private.relay_recipient")
        .fetch_optional(db).await? else{return Ok(None)};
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
    let Some(row) = sqlx::query(
        "select device_token::text,endpoint,p256dh,auth_secret from private.relay_device",
    )
    .fetch_optional(db)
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
    if let Some((title, job)) = sqlx::query_as::<_, (String, Option<String>)>(
        "select title,job_id::text from private.relay_heading",
    )
    .fetch_optional(db)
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
    let n = facts(db, now, internal).await?.unwrap_or(Value::Null);
    let mut out = json!({"id":id(key)?,"lease_token":id(token)?});
    if !recipient::allowed(&n, internal, push)
        || !recipient::target(db, reader, &n, &mut out, push).await?
        || push && !device(db, &mut out).await?
    {
        let suppress = if push {
            crate::invoice_repository::delivery_activity::SUPPRESSED
        } else {
            crate::worker_transitions::SUPPRESSED
        };
        let mut write = sqlx::query(suppress).bind(super::super::period::utc(now));
        if push {
            write = write.bind(super::super::request_keys::fresh()?);
        }
        if write.execute(db).await?.rows_affected() != 1 {
            return Err(INVALID);
        }
        return Ok(None);
    }
    if let Some(until) = quiet(now, &n)? {
        let defer = if push {
            "update private.relay_push set state='pending',available_at=$1::text::timestamptz,lease_until=null,attempts=$2"
        } else {
            "update private.relay_email set state='pending',available_at=$1::text::timestamptz,lease_until=null,attempts=$2,error_code='quiet_hours'"
        };
        sqlx::query(defer)
            .bind(until)
            .bind(attempts.saturating_sub(1).max(0))
            .execute(db)
            .await?;
        return Ok(None);
    }
    out["locale"] = json!(n["locale"].as_str().ok_or(INVALID)?.split('-').next());
    if !push {
        out["kind"] = n["kind"].clone();
        out["recipient"] = n["email"].clone();
        out["message_id"] = json!(format!(
            "<luminovia-notification.{}@luminovia.org>",
            id(key)?
        ));
        heading(db, &n, &mut out).await?;
    }
    let send = if push {
        "update private.relay_push set state='sending',lease_until=$1::text::timestamptz where state='leased'"
    } else {
        "update private.relay_email set state='sending',lease_until=$1::text::timestamptz,error_code=null where state='leased'"
    };
    if sqlx::query(send)
        .bind(after(now, 300)?)
        .execute(db)
        .await?
        .rows_affected()
        != 1
    {
        return Err(INVALID);
    }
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
    let config = sqlx::query_as::<_, (i32, Option<bool>, Option<bool>)>(
        "select version::int,smtp_enabled,configured from private.relay_config",
    )
    .fetch_optional(&mut **tx)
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
    Ok(sqlx::query("update private.relay_email set academy_authorized_at=$1::text::timestamptz where academy_authorized_at is null")
        .bind(now.to_string())
        .execute(&mut **tx)
        .await?
        .rows_affected() == 1)
}
